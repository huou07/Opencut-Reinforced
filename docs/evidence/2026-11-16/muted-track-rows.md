# A muted track keeps its row

Last reviewed: 2026-11-16

## The defect

`build_program` decides `render_track` per track — for audio,
`!track.state.muted() && (!has_audio_solo || track.state.solo())` — and `add_clip`
returns early when the track is not rendered. The meter list was then seeded from
`program.audio_clips`:

```rust
state.track_order = {
    let mut seen = Vec::new();
    for clip in &program.audio_clips {
        if !seen.contains(&clip.track_id) { seen.push(clip.track_id); }
    }
    seen
};
```

So a **muted track had no row at all**. A person who muted a track watched it
disappear from the meter, and had no way to tell "muted" from "deleted", nor to see
which track the remaining silence came from. The list described what was audible
rather than what existed.

## The fix

`PreviewProgram` gained `audio_tracks: Vec<or_core::TrackId>` — every audio track
in the timeline, in order, whether or not it is audible — collected in the same
loop that computes `render_track`, before the mute check is applied:

```rust
if track.kind == TrackKind::Audio {
    audio_tracks.push(track.track_id);
}
```

and the meter list is now `program.audio_tracks.clone()`. A muted track therefore
keeps its row and reads silence, which is the honest reading: nothing is playing on
it, and the reason is visible in the timeline.

The two lists stay separate on purpose. `audio_clips` is what to mix;
`audio_tracks` is what to report. A program that conflated them would have to
either mix a muted track (wrong sound) or hide it (wrong report).

## Proving it, and the first attempt that proved nothing

The first draft of the test constructed a `PreviewProgram` literal with two track
ids and asserted the vector contained both. That asserts on a value the test itself
just built, so it passes against any `build_program` — vacuous.

The committed test goes through `load_program_from_session` on a real one-second
audio track: it asserts the track appears with its clip, mutes it with
`set_timeline_track_state` the way the header does, and then asserts the clip is
**gone from `audio_clips`** while the track is **still in `audio_tracks`**.

**Proven red** by adding `&& render_track` to the push:

```
left: []
right: [TrackId(20c7c739-ed6a-4fa9-9ef0-5dea3d18faef)]
a muted track must keep its meter row, or a person cannot tell muted from deleted
```

The left side is empty, which is the old behaviour: no audible clips, no tracks.

## Three-host gates at `3dbd20a1`

| host | Rust | failed | ignored |
|---|---|---|---|
| macOS | **1 214** | 0 | 33 |
| Debian | **1 213** | 0 | 33 |
| Windows | **1 193** | 0 | 33 |

All three trees clean at that revision.

## Limits

- The row shows silence, not a "muted" label. The timeline header already draws the
  mute state and this panel has no room for a second copy of it; what mattered was
  that the row exists and cannot be mistaken for a deleted track.
- A track with no clips at all is also listed, for the same reason: it exists in the
  timeline, so the meter should not be a list of coincidences.
