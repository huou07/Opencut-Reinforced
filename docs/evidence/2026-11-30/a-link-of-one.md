# A link of one, and the command that wrote a project nobody could open

Occurred: 2026-11-30

## The symptom, two commands apart

```text
$ or timeline link --project comp5.orproj --clip <one id> --json
{ "error": { "category": "project_file", "code": "STORAGE_FAILURE",
             "message": "STORAGE_FAILURE: project document is invalid: project schema version 17 data is invalid" } }
```

and the command after it, and the one after that — every verb that touched the project reported
the file as damaged. `or project summary` still worked, `or timeline plan` still worked, so the
file was not damaged at all: the project had been MUTATED into a state its own writer refuses.

## Why

`ProjectTimeline::validate` (`crates/or_core/src/timeline.rs:5920`) carries:

```rust
let mut link_counts: HashMap<LinkId, usize> = HashMap::new();
…
if link_counts.values().any(|count| *count < 2) {
```

with the comment *"a link on its own is a group of one, which moves and trims nothing and is the
state a hand-edited file or a half-finished delete leaves behind; it is refused here so no later
command has to reason about it."*

`apply_timeline_clips_link` checked that every named clip EXISTS, then wrote the link. Nothing
checked that the group would have a second member, so linking one clip wrote a project that only
failed on the next save — a defect that arrives one command after its cause, which is the worst
kind to attribute.

## The fix, and the case it must not break

`OperationErrorCode::TimelineLinkNeedsAnotherClip`, Display *"a link holds at least two clips, so
one clip has nothing to be linked to"*, mapped to `TIMELINE_LINK_NEEDS_ANOTHER_CLIP` and given a
sentence in the app's table.

The count is over the WHOLE timeline rather than the named clips, and that is the part worth
stating: joining an existing group by naming only the third clip is legal, because the group it
joins already has its second member. A first version of this rule that counted the named clips
would have refused work a person had asked for — the lane proves both halves:

```text
timeline.clips.link [CLIP_A]                 -> refused, project UNCHANGED
timeline.clips.link [CLIP_A, CLIP_B]         -> a group of two
timeline.clips.link [CLIP_C] { link: that }  -> joins it, three members
```

**Proven red** by `if false && members < 2`: both halves of the lane fail.

## What this does NOT claim

* **The validator keeps its rule.** It has to run on every read, because a hand-edited file is a
  door the commands do not close.
* **`timeline link --clip` with a value that looks like a second flag is still the shell's
  problem.** The CLI takes `--clip` once per id; a quoting mistake in a shell that word-splits
  an id into two arguments is refused as an unknown option, which is the right answer.
