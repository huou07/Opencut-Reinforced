# The render plan: what a frame depends on, before a pixel is drawn

Two matrix rows read the same way: `Dirty-region / partial re-render | MISSING |
— | a change re-renders the frame` and `Render-plan compiler (dead-node, fuse,
reuse) | MISSING | — | no graph to compile yet`.

The second sentence was wrong about the first half and right about the second.
The timeline **is** a graph — a frame is already built by walking it — so there
was something to compile; what did not exist was anything that answered, before
a decoder was opened, which of that work can be skipped.

## The three questions

A person editing a ten-minute project with fifty clips does not ask "how does
this frame look". They ask:

1. **Which clips reach this frame?** Two of fifty. A renderer that decodes every
   clip for every frame does fifty times the work and calls it the timeline.
2. **Which of that work is dead?** A hidden track draws nothing. An audio track
   draws nothing. A layer at zero opacity draws nothing. A mask with no area
   covers nothing. Each of those still costs a decode if the question is asked
   after the decoder has run.
3. **What does a change actually invalidate?** A re-render that redraws the whole
   project answers a question nobody asked.

`or_core::RenderPlan` answers all three from the document alone, in integers and
exact rationals, with no GPU, no decoder and no clock. That is deliberate: a plan
is the part of rendering that can be **checked**, so it belongs in a lane rather
than in a profile.

## Shape

```rust
pub struct RenderPlan {
    pub schema_version: u32,       // RENDER_PLAN_SCHEMA_VERSION = 1
    pub project: String,           // whose plan this is
    pub revision: u64,             // which revision it describes
    pub frame_rate_numerator: u32,
    pub frame_rate_denominator: u32,
    pub frame_count: u64,
    pub clips: Vec<PlannedClip>,   // every clip, live or dead
    pub segments: Vec<PlanSegment>,
    pub digest: String,            // "did this change?" in one string
}
```

A `PlannedClip` carries its track and clip index (the draw order a compositor
needs), its first and end frame, and a `dead: Option<DeadReason>`. A
`PlanSegment` is a span over which the set of contributing clips does not change,
with the live clip indices in draw order.

### Why a segment ends where it ends

A boundary is a clip's start, a clip's end, or the project end. A fade, a
keyframe or an effect value changes what a clip *looks like*, not *which* clips
contribute — so it does not split a segment. Splitting there would produce a plan
with one segment per frame: precise, unreadable, and useless.

### Dead, with a reason

`DeadReason` is an enum rather than a boolean because "0 clips on this frame" is
an answer a person needs to be able to argue with:

| reason | wire name | the sentence a person reads |
|---|---|---|
| `TrackHidden` | `track_hidden` | the track is hidden |
| `NotAVisualTrack` | `not_a_visual_track` | an audio track draws no picture |
| `FullyTransparent` | `fully_transparent` | the clip is fully transparent |
| `EmptyMask` | `empty_mask` | the mask keeps no area |
| `EmptyCrop` | `empty_crop` | the crop keeps no area |

`NotAVisualTrack` exists because a **visible** audio track draws nothing, and
reporting it as "hidden" would send a person to a switch that is already on. The
order of the checks matters too: a hidden track is reported as hidden even when
its clips are also transparent, because the track is the decision the person made
first and the one they can find again.

**A reason that had to be deleted.** The first draft also had `EmptyContent`, for
a text or caption clip whose text is blank. No such clip can reach a plan:
`validate_clip_state` refuses `text.trim().is_empty()` outright, so the branch
could never run. It was removed rather than left as coverage that reads well and
tests nothing — the same rule that says a lane must construct the case its guard
exists for says a variant must have a case that can exist.

### The two refusals

`RenderPlan::of` answers `None` for a project with **no frame rate** or **no
content end**. That is not an empty plan: a plan without a clock describes
nothing, and answering "zero frames" would hide a document that cannot be
rendered. `MAX_RENDER_PLAN_SEGMENTS = 4_096` and `MAX_RENDER_PLAN_CLIPS = 2_048`
bound the allocation, because the honest segment count is `2 × clips + 1` and the
cap is for a file that lies about that.

## Re-render: frames, not clips

`dirty_frames(&self, other)` returns FRAMES. That is the shape a renderer can act
on: a clip whose settings moved but which is dead on every frame changes no
pixels, and naming it would send a renderer to redraw frames that come out
identical. A different project, frame rate or frame count makes every frame
differ — nothing about the old plan applies.

`frames_touched_by(plan, clip_id)` is the narrow question behind it: which frames
can a change to this clip possibly affect. A dead clip touches nothing, and an
unknown id touches nothing rather than everything.

## The verb

```
or timeline plan --project PATH|--attach DESCRIPTOR [--at SECONDS] [--dead] [--segments] [--json]
```

Measured on a real project (two clips at 0–2 s and 4–6 s on one video track, at
30 fps):

```
$ or timeline plan --project p.orproj --at 1 --segments --json
{ "frame_count": 180, "segment_count": 3, "dead_count": 0,
  "draws": ["33333333-…"], "at": 30, "digest": "62b543c1…" }
```

```
$ or timeline plan --project p.orproj --at 1 --dead      # after --visible false
180 frames at 30/1 · 1 segments · frame 30 draws 0 clip(s) · 2 clip(s) draw nothing
  33333333-… frames 0..60 — the track is hidden
  44444444-… frames 120..180 — the track is hidden
```

```
$ or timeline plan --project p.orproj --at 999
--at 29970 is past the end of this render (180 frames)
```

The frame counter comes from the project's OWN rate, read through
`sequence_frame_rate()`, so a 24 fps project and a 60 fps project ask about
different frames for the same second.

## Lanes

Fourteen in `crates/or_core/src/application/tests/plan.rs` plus one CLI lane in
`crates/or_cli/tests/commands.rs`:

- `a_frame_names_only_the_clips_that_reach_it` — the gap between two clips draws
  nothing.
- `the_segments_cover_every_frame_exactly_once` — contiguous, non-empty, ending at
  `frame_count`.
- `a_hidden_track_is_dead_and_says_so` — reported with the sentence, and excluded
  from `clips_for`.
- `an_audio_track_is_dead_for_its_own_reason_not_because_it_is_hidden` — a visible
  audio track is `not_a_visual_track`.
- `a_change_to_one_clip_dirties_only_the_frames_it_can_reach` — two bands only:
  the frames the clip arrived at and the frames it left.
- `an_unchanged_project_dirties_nothing`, `a_project_with_no_frame_rate_cannot_be_planned`,
  `a_project_with_no_end_cannot_be_planned`, `a_frame_time_is_derived_from_the_plans_own_rate`,
  `a_plan_round_trips_through_json`, `the_frames_a_clip_touches_are_the_ones_a_rerender_must_redo`.
- `the_plan_verb_names_the_clip_a_frame_draws_and_what_draws_nothing` (CLI) —
  builds a text-clip project through the verbs, asks about frame 30 and about the
  gap, hides the track and reads the reason, and refuses `--at 999`.

Proven red three ways:

- Planning dead clips into frames:
  `assertion left == right failed: a dead clip must not be planned into a frame`.
- Reporting every frame dirty when nothing changed:
  `assertion failed: plan.dirty_frames(&again).is_empty()`.
- Removing the past-the-end refusal: the CLI lane fails on the complaint text.

Two lane fixtures had to be corrected rather than made to pass:

1. The dirty lane first moved the LAST clip, which changed the render's length —
   so every frame differed and the lane was measuring the truncation instead of
   the reach of a change. It now pins the end with a third clip.
2. `a_frame_names_only_the_clips_that_reach_it` asserted 120 frames for a fixture
   whose last clip ends at six seconds (180). The arithmetic the plan reported was
   right; the lane's expectation was not.

## What this is not

- **Not a second renderer.** The plan never decides what a frame looks like;
  `FrameDigest` and the compositor do that. It decides which recorded decisions
  apply — which is why it can be compared, cached and explained.
- **Not fusion or reuse.** Nothing is merged and no intermediate is cached across
  frames. The rows named "dead-node, fuse, reuse": the dead-node half is here, and
  the other two are not claimed.
- **Not wired into the exporter yet.** The plan is askable (CLI) and testable
  (library); the PNG-sequence and video writers still loop `0..frame_count`. Wiring
  it in is the next step, and it is named rather than implied.
- **No GPU cost model.** A plan counts clips and frames, not milliseconds.
