# A refusal that named nothing

Occurred: 2026-11-30

## Found by using it

```text
$ or timeline insert-text --project p.orproj --track <a VIDEO track> \
    --at 5/1 --duration 1/1 --text "Wrong track" --json
{ "error": { "category": "application", "code": "INVALID_ARGUMENTS",
             "message": "operation arguments are invalid" } }
```

The arguments were all well formed. The clip was a title and the track was a video track, and
`validate_clip_state` (`crates/or_core/src/application/timeline.rs:4551`) ends every match arm
it does not recognise with `InvalidArguments` — the same code it uses for a malformed envelope,
a negative start, a zero duration and an invalid formatting block. A person reading that
sentence cannot tell which of five things to change.

## Why it is the fifth case and not a new kind of thing

Four pairs are legal, all in that one match:

| content | track |
|---|---|
| `Media` | `Video` or `Audio` |
| `Text` | `Text` |
| `Caption` | `Caption` |
| `Compound` | `Video` |

Everything else is a clip that will never be legal on that track, and the codebase already names
the sibling case — `TimelineMediaIncompatible` says "media has no stream compatible with the
timeline track" — so the gap was a missing code, not a missing idea.

## The fix

`OperationErrorCode::TimelineClipKindIncompatible`, Display `that kind of clip cannot sit on
that kind of track`, mapped in the bridge to `TIMELINE_CLIP_KIND_INCOMPATIBLE`, and given a
sentence in the app's one table: *"That clip cannot sit on that track. A title goes on a text
track, a caption on a caption track, and a sequence clip on a video track."*

## A lane that was part of the problem

`a_compound_clip_may_not_sit_on_an_audio_track` accepted **either** `InvalidArguments` **or**
`TimelineMediaIncompatible`:

```rust
assert!(error.code == OperationErrorCode::InvalidArguments
        || error.code == OperationErrorCode::TimelineMediaIncompatible, …);
```

A refusal that could be one of two things cannot notice when it becomes the less useful one. It
now asserts the pair and nothing else, and a second lane covers a title on a video track.
**Proven red** by restoring `InvalidArguments`: `left: InvalidArguments, right:
TimelineClipKindIncompatible`.

## The line between "bad argument" and "wrong pair", drawn by two lanes

The first version of this change reported the new code for the SETTINGS/track mismatch as well,
and two existing lanes failed:

```text
clips::video_visual_settings_update_validation_history_and_serialization_are_exact
recut::a_keyframe_past_the_new_end_is_still_refused_when_the_caller_sends_it
  left: TimelineClipKindIncompatible
 right: InvalidArguments
```

They were right and the change was wrong. A settings block that cannot be valid for its own
track kind — a keyframe past the end, a mask out of range — is a **bad argument**, and the
person's next step is to fix it. A clip kind with no track kind it may sit on is a **wrong
pair**, and the next step is to move the clip. Both now say which, and
`a_compound_clip_may_not_sit_on_an_audio_track` shows the seam: a compound clip carries VISUAL
settings, so an audio track refuses it one check earlier, as `InvalidArguments` — the lane now
says so with the reason instead of accepting either code.

## What this does NOT claim

* **The track is still not consulted for a LEGAL pair.** A text clip on a text track is legal
  whatever the track's size or lock; the lock is refused separately, by
  `TIMELINE_TRACK_LOCKED`, and both were verified through the verbs.
* **The remaining `InvalidArguments` uses in that function are unchanged**: a negative start, a
  non-positive duration and an invalid formatting block really are one thing — a bad argument —
  and splitting them would be three ways to say the same sentence.

# A second refusal of the same family: the plan that named two faults as one

```text
$ or timeline plan --project p.orproj --json     # rate 30/1 already set, one empty track
{ "message": "this project has no frame rate or no content, so there is nothing to plan" }
```

The rate was set. The sentence offered a cause that could not apply, and a person who had just
set it would read the message twice looking for what they had missed.

`RenderPlan::of` answers `None` for three different reasons — no `sequence_frame_rate`, no
`content_end`, and a `content_end` that rounds to zero frames — and the verb reported all three
as one sentence. Two causes, two sentences, each naming the action:

| state | sentence |
|---|---|
| no rate | "this project has no frame rate, so there are no frames to plan: set one with `timeline set-frame-rate`" |
| rate, no timed content | "this project's timeline holds no timed content, so there are no frames to plan: add a clip" |

Lane `a_project_with_nothing_to_plan_says_which_nothing` asserts both, and asserts that the
second does **not** mention a frame rate — the negative half is the whole point. **Proven red** by
restoring the single sentence.

The zero-frame case has no separate sentence on purpose: a rate and a content end that rounds to
no frame is a project whose content is shorter than one frame, which the "add a clip" sentence
already answers honestly, and inventing a third sentence for it would be a third thing to keep
true.
