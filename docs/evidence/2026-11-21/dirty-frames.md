# A plan that could not see a grade

The mission asks for a renderer that "re-renders exactly the part that changed".
The previous slice built `or_core::RenderPlan` — what a frame depends on, which
clips are dead and why, and `dirty_frames(&other)` — and the handoff named what
was still missing: *the plan is askable but not obeyed*. Before wiring it into an
exporter, I measured it on the real ten-minute project.

## The measurement that failed

```
or timeline plan --project 17.orproj --save /tmp/p0.json
or timeline set-clip-visual --project 17.orproj --clip <one clip> --brightness 300
or timeline plan --project 17.orproj --since /tmp/p0.json
```

Before the fix:

```
digest equal: True
0 of 18000 frames changed since that plan (0.0 %)
```

A grade is the commonest edit in an editor, and the plan answered that nothing
had changed. **The plan described geometry and deadness and never the settings.**
Its digest hashed each clip's identity, its first and last frame and its dead
reason — so moving a clip changed the plan, and re-grading one did not.

That is worse than a missing feature: `dirty_frames` returning an empty list is a
claim, and everything built on top of it would have re-rendered nothing while
reporting success.

## The fix

- `RenderPlan`'s clip entry gained `digest`, computed by the SAME function a
  render snapshot uses: `crate::render_snapshot::clip_settings_digest`, which was
  private and is now public. One function rather than two, because two answers to
  "did this clip's settings move" is how a re-render skips a frame one of them
  thinks is stale.
- `plan_digest` hashes that per-clip digest, so the plan's own digest moves when a
  grade moves.
- `dirty_frames` compares `(clip_id, digest)` pairs per frame instead of clip ids
  alone. A frame changes when the clips drawing it change **or** when one of them
  changes what it looks like.

## The surfaces

- `or timeline plan --save FILE` writes the plan as its own JSON (not the human
  report: a reader that has to re-derive a plan from a summary is a reader that
  can disagree with the writer).
- `or timeline plan --since FILE` reports `dirty_frame_count` and a capped
  `dirty_frames` list (`shown`, `truncated`, `total`), because the list can be the
  whole render and eighteen thousand numbers at a terminal is not a report.
- Text output gains `N of M frames changed since that plan (X %)`: the number that
  decides whether a re-render is worth starting is "how much of it", not how many.
- A `--since` path that cannot be read, or that is not a plan this build wrote, is
  a usage error naming the file and the reason.

## Measured after

```
317 of 18000 frames changed since that plan (1.8 %)       # one grade on one clip
0 of 18000 frames changed since that plan (0.0 %)         # nothing touched
```

317 frames is the clip's own span (10.6 s at 30 fps) plus the frames its two
transitions reach into — the right answer, and a long way from 18 000.

## Lanes

- `crates/or_core/src/application/tests/plan.rs::a_grade_change_dirties_the_frames_that_clip_covers`
  — grades one of two clips, requires the plan's digest to move, requires the
  dirty list to be non-empty AND confined to the graded clip's own frames.
  Proven red by emptying the digest: `a grade must change the plan, or nothing
  downstream can see it`, with the two hashes printed identical.
- `crates/or_cli/tests/commands.rs::the_plan_verb_names_the_clip_a_frame_draws_and_what_draws_nothing`
  gained the save/compare half: an unchanged project redoes nothing, a graded
  clip redoes frames only inside `120..180`.

## What this is not

- **The exporter still renders `0..frame_count`.** The plan can now answer which
  frames changed; nothing consumes it yet. Wiring it into an export that REUSES
  frames from an earlier delivery is the next step, and it needs the earlier
  frames to exist — a partial re-render is a re-encode with cached frames, not a
  diff of two files.
- **No caching of rendered frames.** The plan says what to redo; keeping decoded
  or composited output between runs is a separate mechanism with its own budget.
- **A digest is not a promise about bytes.** Two settings sets that hash equal
  render the same; a changed encoder, driver or source file can still change the
  picture with the plan unchanged, which is exactly what a render receipt is for.
