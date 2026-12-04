# A clip time that named nothing

**Date:** 2026-12-02
**Defect:** a negative clip start and a zero-length clip were both refused as
`INVALID_ARGUMENTS` — "operation arguments are invalid", which names no field.

## What a person saw

    or timeline insert-clip --at -1/1 --duration 2/1 ...
    INVALID_ARGUMENTS: timeline.clip.insert: operation arguments are invalid

The `insert-clip` envelope has TEN fields. The marker and split verbs were each given a sentence
of their own for exactly this reason (`TIMELINE_MARKER_TIME_INVALID`, "a marker cannot sit before
the start of the timeline"); the clip-time half of that set was never written.

Two new codes in `crates/or_core/src/application/types.rs`, emitted from `validate_clip_state`
in `crates/or_core/src/application/timeline.rs`:

- `TimelineClipStartInvalid` — "a clip cannot start before the timeline does"
- `TimelineClipDurationInvalid` — "a clip needs a duration greater than zero"

Mapped through `crates/or_app_bridge/src/api/project.rs` to `TIMELINE_CLIP_START_INVALID` /
`TIMELINE_CLIP_DURATION_INVALID`, with sentences in
`apps/or_app/lib/project/project_error_message.dart` and keys in its test.

Verified through the CLI, not only in Rust: `--at -1/1` answers `TIMELINE_CLIP_START_INVALID`,
`--duration 0/1` answers `TIMELINE_CLIP_DURATION_INVALID`.

## The asymmetry that is real, and that I got wrong three times

A `source_range.duration` of **zero** derives a zero-length clip and answers
`TimelineClipDurationInvalid`. A **negative** source duration stays `InvalidArguments`, because
the media arm refuses it one step earlier as a malformed RANGE — a negative duration is not a
short clip, it is not a range at all.

I first wrote a lane mapping that claimed BOTH would answer the new code. The product disagreed,
and the product was right. Three attempts to guess the mapping from reading the fixtures all
failed; **printing the code each fixture actually answers** settled it in one run:

    PROBE 9  TimelineClipStartInvalid     (timeline_start.numerator = -1)
    PROBE 11 TimelineClipDurationInvalid  (source_range.duration.numerator = 0)
    PROBE 12 InvalidArguments             (source_range.duration.numerator = -1)

`timeline_arguments_are_strict_and_invalid_times_never_mutate` now derives each fixture's
expected code from its ENVELOPE rather than from its position, so inserting a fixture above these
cannot silently shift every expectation below it. **Proven red twice** — once by reverting the
start branch (`left: InvalidArguments`, `right: TimelineClipStartInvalid`) and once by reverting
the duration branch.

## And a self-inflicted regression, found by an unrelated lane

While reverting a sabotage I patched the FIRST `InvalidArguments` line that matched instead of the
one I had changed, and left `TimelineClipDurationInvalid` on
`apply_timeline_track_set_state`'s `state.is_valid()` check. An unrelated lane —
`a_track_fader_and_pan_travel_with_the_track_state` — failed with

    left: TimelineClipDurationInvalid
    right: InvalidArguments

on a line about a mixer gain. That is exactly what the lane system is for: a two-branch edit in a
7000-line file, and the failure surfaced in a lane that has nothing to do with clips.

## What this does NOT claim

- Nothing validates differently. The same three envelopes are refused; two of them now say which
  field is wrong.
- `source_range` problems stay `InvalidArguments`. Giving each a code would be a different slice,
  and the range arm refuses several things for one reason (a rate mismatch, an unrepresentable
  end, a negative start) that would need care to separate.
