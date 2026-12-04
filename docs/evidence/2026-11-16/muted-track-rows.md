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

## Correction: the first fix did not fix the panel

The change above made `track_order` list every audio track, and the test proved it.
**The panel still lost the row**, because the snapshot filtered the list one layer
further down:

```rust
self.track_order.iter().filter_map(|track_id| {
    let meter = meters.get(track_id)?;   // no meter yet -> the row vanishes
    ...
})
```

A track that is muted, un-soloed, or whose clips are all ahead of the playhead has
**no meter entry at all** — meters are created lazily by `observe_track_levels`
when a block containing that track is mixed. So the list was right and the drawing
list was still a list of tracks that happened to contribute samples.

The previous page claimed this fix was complete. It was not: the test asserted on
`program.audio_tracks`, which is the *input* to the panel, not its output. **A test
one layer above the defect proves the layer above it.**

Fix: `.map(...)` with `meters.get(track_id).copied().unwrap_or_default()`, so a
missing meter reads silence (`Meter::default()` is silence since the earlier fix)
instead of dropping the row. Test `a_track_with_no_meter_still_gets_a_row` asserts
two tracks with no meters produce two rows — **proven red** against the
`filter_map`: `a track with no meter must still be listed, or the row disappears`.

## Correction 2: a video track's soundtrack had no row at all

The GUI journey added this round (`scripts/ui_scenarios/muted-track-row.json`) found
what no Rust lane had: a project whose only sound is **one video clip's own
soundtrack** showed `No audio has played yet.` The panel was audible and empty.

Cause: `audio_tracks` collected `TrackKind::Audio` only, while the mixer pushes an
`AudioClip` for a **video** clip whose source has an audio stream. So the two rules
disagreed — the mixer produced sound for a track the meter never listed. Every Rust
lane passed because they all built audio tracks.

Fix: `fn clip_carries_sound(clip, media_with_audio) -> bool` beside the mixer's own
predicate — a media clip, played forwards, whose source has audio — and a track is
listed when it is an audio track **or** one of its clips carries sound. Test
`a_video_tracks_soundtrack_is_metered`, proven red by reducing `carries_audio` back
to `track.kind == TrackKind::Audio`:
`a video track that puts sound in the mix must have a meter row`.

**This is the third layer of the same defect, and only the GUI found it.** Rounds 14
and 15 fixed the list and the row; this round fixed *which tracks are candidates at
all*. Each was invisible at the layer below it.

## Three-host gates

| revision | host | Rust | failed | ignored |
|---|---|---|---|---|
| `3dbd20a1` | macOS | 1 214 | 0 | 33 |
| `3dbd20a1` | Debian | 1 213 | 0 | 33 |
| `3dbd20a1` | Windows | 1 193 | 0 | 33 |
| `2e94ea32` | macOS | **1 215** | 0 | 33 |
| `2e94ea32` | Debian | **1 214** | 0 | 33 |
| `2e94ea32` | Windows | **1 194** | 0 | 33 |
| `fea2141c`/`23722a15` | macOS | **1 216** | 0 | 33 |
| `23722a15` | Debian | **1 215** | 0 | 33 |
| `23722a15` | Windows | **1 195** | 0 | 33 |

All three trees clean at both revisions.

## Limits

- The row shows silence, not a "muted" label. The timeline header already draws the
  mute state and this panel has no room for a second copy of it; what mattered was
  that the row exists and cannot be mistaken for a deleted track.
- A track with no clips at all is also listed, for the same reason: it exists in the
  timeline, so the meter should not be a list of coincidences.
