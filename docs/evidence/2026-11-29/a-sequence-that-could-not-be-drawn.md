# A sequence that could not be drawn

Date: 2026-11-29

## How it was found

The increment before this one let a title be put inside a sequence, with a lane proving the
clip lands and three widget lanes proving the button exists. Its commit message claimed the
dead end was closed.

It was not. The next lane walked the whole path a person takes — create the sequence, add a
text track, insert a title, place a compound clip on the root, load the programme — and got:

```
the programme loads: PreviewError { code: "PREVIEW_QUERY_FAILED",
  message: "timeline track was not found" }
```

## The cause

`resolve_sequence_program` documented the right thing and did the wrong one:

```rust
// The view IS the page: a sequence's whole timeline arrives in one answer, so
// the layout is handed the tracks and clips it would otherwise have to ask for
// track by track. That is why this path does not go through `lay_out_tracks`
// — it has no paging to do and no way to page.
let tracks: Vec<TimelineTrackSummaryV2> = …
let layout = lay_out_tracks(key, depth + 1, tracks, …)?;   // ← it did exactly that
```

`lay_out_tracks` calls `list_clips` per track, which asks `timeline.clips` for that track id
— against the ROOT timeline. A sequence's track ids exist nowhere in the root, so the query
answers `TimelineTrackNotFound` and the whole programme fails.

## Why no lane caught it

Because a sequence could not be given a track until the previous increment. With no tracks,
`lay_out_tracks` had nothing to iterate and the wrong call was invisible. The gap and the
defect masked each other: nobody could fill a sequence, so nobody could see that filling one
did not draw it.

That is the argument for a lane that walks the WHOLE path rather than a lane per increment.
Every increment here had passing lanes. The defect lived in the join between two of them —
one wrote a clip the other never read.

## The fix

`resolve_sequence_program` now calls `lay_out`, handing it the view's own clips:

```rust
let track_clips: Vec<Vec<TimelineClipState>> = view
    .tracks
    .iter()
    .map(|track| track.clips.clone())
    .collect();
let layout = lay_out(key, depth + 1, tracks, track_clips, …)?;
```

`lay_out` is the function that exists for exactly this: its own doc says two readers produce
track clips — "the paged root queries and a held sequence's own one-answer view" — and that
the rules after that point must be the same set. The reader was the only thing that differed,
and it was wrong.

## The lane

`a_title_written_inside_a_sequence_is_what_the_compound_clip_draws` asserts four things, and
each rules out a different way of being wrong:

| claim | what it rules out |
|---|---|
| the compound clip is laid out once | the clip never reaching the root layout |
| the nested programme holds a text clip | the title landing where the layout never reads |
| the frame carries ink | a blank frame |
| the frame equals the sequence drawn alone, byte for byte | a frame that is *nearly* right |

**Proven red** by routing the layout back through `lay_out_tracks`: the lane fails with the
`TimelineTrackNotFound` sentence above — the same sentence a person would have seen.

The lane ALSO renders through `render_integrated` with the export's own arguments, and
requires ink and byte equality there too. That is not redundancy: `render_with_size`
delegates to `render_integrated`, so a nested branch written for the preview alone would
keep the preview half of this lane green while every export wrote a black rectangle.

## The end-to-end proof, through the real verbs

Before the lane existed the whole path was walked by hand on a scratch project, because
the thing that failed was a seam between doors rather than a frame in memory:

    $ or timeline add-sequence --name Inner                     → sequence_id
    $ or timeline in-sequence --id … --do timeline.track.add    → a text track inside it
    $ or timeline in-sequence --id … --do timeline.clip.insert_content
                                                                → a title inside it
    $ or timeline insert-compound --track … --sequence …        → a compound clip on the root
    $ or timeline set-frame-rate --rate 30/1
    $ or timeline set-canvas --width 1280 --height 720
    $ or session serve --file p.orproj --descriptor session.json
    $ or export start --attach session.json --destination out.webm --profile webm

`ffprobe` on the result: `codec_name=vp9 width=1280 height=720 nb_read_frames=120`, and
frame 60 decoded to 3 686 400 bytes with 204 distinct colours — ink where a blank frame
would have been transparent.

Deleting the compound clip from a COPY of the project makes the export refuse with
`EXPORT_EMPTY_TIMELINE` — the strongest form of the claim available: with the sequence
removed there is no timed content at all, so the 120 frames could only have come from the
compound clip drawing its sequence.

Two things this walk exposed that no lane had:

1. **`timeline.clip.insert_content` inside a sequence requires the COMPLETE settings
   envelope** — `ClipSettings::Visual(VisualSettings::default())` serialises to fields a
   hand-written JSON does not guess (an `audio` block with fades, `transition_in`/`out` as
   explicit nulls, `transform.x_milli_canvas` rather than a position pair). A hand-spelled
   envelope answers `INVALID_ARGUMENTS` with no hint which key is missing. The lane now
   builds it with `serde_json::to_value`, which is what the CLI does.
2. **`timeline.tracks` answers under `timeline_tracks_v2`, not `tracks`**, and a clip id
   lives on `change_set.changes[0].clip_id` — small things, but a person scripting an
   export hits them before the first frame.

## What this does NOT claim

- **Not that every nested read is paged.** A sequence is bounded by one document and arrives
  whole; the root still pages, and that difference is deliberate.
- **Not that the previous increments were wasted.** They were correct as far as they went, and
  the button and the verb are what make this lane possible to write at all.
