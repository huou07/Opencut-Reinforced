# Composition links: a render that remembers what it came from

Date: 2026-11-18. Host: macOS (Apple M5). Revision: the composition-links slice.

## The gap this closes

`or motion materialize` produces bytes. Once those bytes are imported they are a media
item like any other: the code, the scene or the settings that produced them are gone.
So editing a scene leaves the timeline showing the OLD render, and nothing on screen
says so. The only route back is to find the source, render again, and import again —
and if the source moved or the frame rate changed, the timeline changes silently.

The capability matrix carried `Linked composition (re-render on demand) | MISSING`.

## The model

`crates/or_core/src/composition_link.rs`. A `CompositionLink` records the four facts
that make a render reproducible:

- `source_kind` — `Code` or `Scene`, the two motion inputs that exist.
- `source` — the file, stored RELATIVE to the project when it lives inside it.
- `media_id` — the media item the render became.
- `output` — the file the render wrote.
- `render` — `CompositionRender { frame_rate_numerator, frame_rate_denominator, width,
  height }`.
- `digest` — 16 lowercase hex digits.

Staleness is then a COMPARISON, not an opinion: read the source now, hash it with the
recorded render parameters, compare.

### Why the digest covers the parameters

The same code at 60 fps is a different file from the same code at 30. A digest over
the source bytes alone would call that render current and the timeline would keep the
30 fps file forever. The parameters are also separated from the bytes by a marker
(`\x00or-render\x00`) so a source that ENDS in the digits of a frame rate cannot
collide with a different rate over shorter bytes.

FNV-1a, not a cryptographic hash: the question is "did the inputs change", there is no
adversary, and a dependency-free function keeps the core's dependency set honest.

### Three states, because two of them need different answers

- `current` — the source produces the recorded digest.
- `stale` — it produced a different one.
- `missing` — it could not be read at all.

Collapsing `missing` into `stale` would tell a person to re-render when what they need
to do is find the file. The `detail` field carries the reason it could not be read.

### A separate file, not a project field

`compositions.json` beside the project, like the session row: a render link is not
content a viewer of the finished video sees, and a project must open in a build that
predates it. A MISSING file is an empty ledger and a PRESENT-BUT-BROKEN one is an
error — the same rule the workspace session follows, because replacing a ledger that
cannot be read erases every link it held on the next save.

### Paths

A source inside the project is stored relative (`motion/scene.js`), because a portable
project has no absolute paths in it — the same rule the workspace manifest follows. A
source outside stays absolute, since it has no relative form. A relative path that
climbs out with `..` is REFUSED rather than followed: a ledger is a file, a file can be
edited, and following it out of the folder is how one project reads another's source.

## The defect that only the verb found

The id is derived from the digest when the caller does not name one, which is the
convenient default. That made the ledger's "replace the row with the same id" rule
useless for the case it existed for: editing the source changed the digest, so it
changed the id, so a re-record left the STALE row and added a CURRENT one beside it.
One clip, two rows, two states — and `composition_count` went from 1 to 2 after a single
re-record. Measured on a real project, not inferred.

The fix is to replace by MEDIA ITEM: a media item reaches the timeline once, so it holds
one link. Every model lane had passed, because a model lane can call `record` with
whatever id it likes; the lane that catches it goes through the verb
(`a_composition_link_reports_a_stale_source_and_a_refresh_keeps_one_row`) and the first
draft of the MODEL lane also failed to catch it, because its fixture built the second
link with a different media id — a different clip, proving nothing. Both are corrected.

## Lanes

Eleven: ten in `crates/or_core/src/composition_link.rs` and one through the verb.

- `the_digest_moves_with_the_bytes_and_with_every_parameter` — four separate assertions,
  because three can pass while one is broken. Proven red by making the digest ignore the
  render parameters: `the same code at 60 fps is a different file, so it must be a
  different digest` with `left: "1a0154978e168e61" right: "1a0154978e168e61"`.
- `a_link_reports_stale_and_missing_apart` — proven red by forcing `Current`:
  `an edited source must be reported stale / left: Current right: Stale`.
- `a_re_render_of_one_clip_keeps_one_row_whatever_its_id` — proven red by restoring
  replace-by-id; the failure names both rows and both digests.
- `a_refresh_replaces_its_row_instead_of_adding_one`, `a_ledger_round_trips_and_a_broken_one_is_refused`,
  `a_hand_edited_ledger_is_refused_rather_than_trusted` (a mangled digest, an UPPERCASE
  digest, a duplicate id, a future schema version — all through the FILE, because a
  file is what can be edited), `a_link_cannot_read_outside_its_project`,
  `a_render_duration_is_derived_from_its_own_clock`,
  `a_source_inside_the_project_is_stored_relative_to_it`,
  `a_link_must_be_well_formed_before_it_is_recorded`.
- `a_composition_link_reports_a_stale_source_and_a_refresh_keeps_one_row` in
  `crates/or_cli/tests/commands.rs`: record → current; edit → stale with a different
  observed digest; re-record → still ONE row; remove the file → missing with a reason;
  remove the link → zero rows.

## Surfaces

`or composition list --project PATH [--stale]`, `or composition status --project PATH
--id LINK_ID`, `or composition record ... --kind code|scene --media MEDIA_ID
--output PATH`, `or composition remove --project PATH --id LINK_ID`. The render
parameters are read from the PROJECT's own sequence settings when the link is recorded,
because a link that recorded 30 fps for a project rendered at 25 would report every
render stale the moment it was made.

A real run: `record` wrote `link-f7e147938b95`, `list` reported `current` with the source
stored as `motion/scene.js`, editing the source flipped it to `stale` with
`observed_digest 3fdcd760d1233e1a`, deleting the source reported `missing` with
`No such file or directory (os error 2)`, and the count went 1 → 1 on a refresh after
the fix (it went 1 → 2 before).

## What this is not

- **No automatic re-render.** The ledger REPORTS; nothing watches a file or refreshes a
  render on its own. `or motion materialize` still has to be run, and the operator has to
  run it.
- **No automatic import.** A re-render writes a file; putting it back on the timeline
  still means importing it, and nothing tracks that the new bytes are the ones the clip
  plays.
- **No project-file linkage.** The ledger holds a `media_id` string and does not verify
  that the project still has that media item, or that the clip still points at it. A
  deleted-then-reimported clip keeps a link that names an id nothing uses.
- **No GUI.** There is no indicator in the timeline or the inspector that a clip came
  from a stale composition, so the report is only visible to someone who runs the verb.
- **No dependency graph.** A code file that imports another is one digest over one file;
  editing an imported module is invisible to it.
- **No re-render of a whole composition from the ledger.** `record` has no matching
  "refresh this link" verb that drives `materialize` and re-imports.
