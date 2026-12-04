# A clip longer than its file

**Date:** 2026-12-02
**Defect:** a clip that asks for more of its source than the source holds was refused with
`operation arguments are invalid` — a sentence that names none of the four numbers involved.

    $ or timeline insert-clip --project p --track T --media M --at 200/1 --duration 10/1
    operation arguments are invalid

The media is half a second long. The clip asked for ten. The refusal was CORRECT and the sentence
described nothing: not the clip's duration, not the media's, not that the two were related.

## How it surfaced

I was building a 2000-clip project to time the clip-page query and reached for
`crates/or_media/tests/fixtures/tiny.mkv`, which is **1/2 s** and 16×16. Every insert failed with
`INVALID_ARGUMENTS` and the first fifteen attempts were mine: I assumed the fixture was longer, then
that a block meant a different thing, then that the track id was wrong. A person meeting this in the
editor would have had exactly one sentence to work from and it said nothing.

## The line that separates it

The validation block in `validate_clip_state` has SIX conditions and five of them are malformed
arguments: a negative source start, a non-positive duration, a playback rate past 16×, a rate that
does not agree with the clip's length, an arithmetic overflow. The sixth is different in kind:

    if stream_duration.or(media.metadata().duration()).is_some_and(|d| source_end > d) {
        return Err(OperationError::new(OperationErrorCode::TimelineSourceRangeOutsideMedia));
    }

`source_end` is past the end of what was recorded. Nothing is malformed — the caller asked for media
that does not exist. Its own code because the ANSWER is different: not "fix your envelope" but
"this file is shorter than you think", which is a fact about the project rather than about the call.

## Fixed

`TimelineSourceRangeOutsideMedia` → `TIMELINE_SOURCE_RANGE_OUTSIDE_MEDIA` → and, in the app,
"The clip asks for more of its file than the file holds. Shorten it, or start it later in the
recording."

    $ or timeline insert-clip --project p --track T --media M --at 400/1 --duration 10/1
    a clip cannot use more of its source than the source has

**Lane** `timeline_clip_validation_uses_compatible_stream_and_known_duration_bounds` already had
two fixtures for this refusal and asserted `InvalidArguments` for both. They now name the new code,
and they cover the two inputs that produce it: the matching STREAM's duration (`6 s` of a `5 s`
stream) and the CONTAINER's as the fallback (`4 s + 2 s` against a `5 s` container). **Proven red**
by reverting the code: the lane fails on the first fixture.

**The Dart gate was proven red too**, by deleting the sentence:
`a person would read the engine's own words for ["TIMELINE_SOURCE_RANGE_OUTSIDE_MEDIA"]`.

**A second lane was asserting the old code and had to be found by running the whole suite**, not by
reading the diff: `timeline_clip_trim_allows_exact_earlier_extension_and_enforces_source_bounds`
trims a clip's END later than its source allows and pinned `InvalidArguments`. That is the same
refusal reached through a different verb — the block is shared — so it now names the new code too.
829 or_core lanes green afterwards, where the first run was 828 plus one failure.

## What this does NOT claim

- The other five conditions in that block still answer `InvalidArguments`, and two of the six are
  arguable: a playback rate past 16× is a NUMBER a person can type, and it now shares a sentence
  with a bad id. Each was left alone deliberately — a rate bound is a policy limit rather than a
  fact about the file — but "the rest are malformed envelopes" is a judgement, not a measurement.
- `source_end > duration` uses the stream's duration when it states one and the container's
  otherwise. A file whose container over-states its stream therefore accepts a clip that will read
  as frozen at the end. That is the metadata's claim and this check cannot see past it.
