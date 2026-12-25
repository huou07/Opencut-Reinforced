# Clip writes from the browser — what a page has to restate, and the three ways out

Last reviewed: 2026-12-10

Scope: the clip-level controls that still throw `UnsupportedError` in
`apps/or_app/lib/project/remote_project_gateway.dart`. Every one of them ends at the same
command, and that command takes a whole clip. This page records what that costs, measured,
so the next attempt starts from the shape of the problem instead of from the first control
that fails.

## The command

`timeline.clip.update` (`crates/or_core/src/application/mod.rs:29`) is the only way to
change a clip's settings. Its argument is whole:

```rust
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TimelineClipUpdateArguments {
    clip_id: ClipId,
    timeline_duration: RationalTimeArguments,
    content: ClipContent,
    settings: ClipSettings,
}
```

`ClipContent` (`crates/or_core/src/timeline.rs:516`) is an externally tagged enum —
`{"media": {media_id, source_range, playback_rate, reversed, frozen}}`,
`{"text": {text, formatting}}`, `{"caption": …}`, `{"compound": …}` — and `ClipSettings`
(`:4704`) is `{visual | audio}` where the visual half carries `transform`, `crop`,
`opacity`, `effects`, `transition_in`, `transition_out` and the audio half carries
`gain_millidecibels`, `pan_basis_points`, `fade_in`, `fade_out`, `noise_reduction_decibels`.
There is no "write one field" variant of this command, and `deny_unknown_fields` means a
key the page makes up is a refusal rather than something ignored.

So the nine inspector controls that a page draws — gain, pan, fades, noise reduction,
opacity, the seven transform numbers, crop, effect stack, transitions — all need the whole
clip restated, which is the same read-first-write-whole problem the mixer had, one level
down.

## What the read gives back

`timeline.clips` (schema 2) answers one page of clips. Measured on 2026-12-10 against a
project with one media clip, the body is:

```
top keys:    ['clip_id', 'content', 'settings', 'timeline_duration', 'timeline_start']
content keys:['media_id', 'source_range', 'type']        ← a "type" TAG, not the argument's shape
settings:    ['kind', 'value']                            ← {kind: 'visual', value: {...}}
visual value subkeys: audio, crop, effects, opacity, transform, transition_in, transition_out
```

Two differences matter:

- `content` carries `"type": "media"` where the argument wants the variant as the KEY
  (`{"media": {…}}`). A page has to translate the tag into the variant name — a small table,
  but a table.
- The settings are already `{kind, value}`, which is exactly `ClipSettings`'s externally
  tagged shape, so the settings half can be round-tripped verbatim the way
  `ProjectTrackEffect.parameters` is: read it, change the one number, send it back.

Nothing else is missing: `timeline_duration` and `timeline_start` are both in the answer,
so a restatement has every field the command needs.

## The three ways out

1. **Round-trip the clip document in the page.** Keep the `content` and `settings` maps the
   query returned on the model (as `ProjectTrackEffect` now keeps `parameters`), translate
   the content tag into the variant key, change the one number a control moved, and send it
   back. Cost: one mapping table of four content variants, and a lane per control proving
   the restatement carries the other fields unchanged. This is the same shape that already
   works for track state and for a track's grade, so it is the smallest step from here, and
   it keeps the engine's knowledge in one place (the query's own output).
2. **A host-side narrow write.** Add a method on the web surface that takes the field-level
   intent and does the merge where the file is, beside `merged_track_state`. Cost: new host
   API for nine controls, and the browser's write path stops being the same `/api/command`
   the window and the CLI use — which is the property the rest of this surface is built on.
3. **New core commands that write one field.** The cleanest domain answer and the largest
   change: nine command ids, their argument structs, their history entries and their tests,
   for an audience that is currently one page. Nothing measured so far justifies that; the
   whole-clip command exists because a clip's fields interact (a rate change moves the
   timeline duration, a crop and a transform both scale the picture).

Recommendation: (1), one control at a time, starting with audio gain/pan/fades because
those four live under one `settings.value.audio` map and share one lane.

**Started 2026-12-10**: the four audio scalars are routed this way —
`getTimelineClipAudioSettings` and `updateTimelineClipAudioSettings` in
`apps/or_app/lib/project/remote_project_gateway.dart`, with the two translations as one line
each and `apps/or_app/test/remote_clip_audio_test.dart` proving the untouched visual fields
survive. The stages with their own parameters (EQ, compressor, echo, the curves, hum
removal, de-essing, de-reverb, reverb, chorus, pitch) are refused by name instead of
dropped, so the next control is a deliberate choice rather than a silent loss. Record the
restatement in the same way the mixer's is recorded — the lane asserts the fields nobody
touched, not only the field that moved.

## What this page does not decide

Whether the page should be able to write clips whose content is `compound` (a sequence) or
`caption` at all: the browser has no drill-in and no caption editor today, so those variants
would be pure restatement with no control behind them. Measure again when a control exists.
