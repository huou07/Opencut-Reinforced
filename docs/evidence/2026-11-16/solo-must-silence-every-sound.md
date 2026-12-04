# A solo that only counted audio tracks

Last reviewed: 2026-11-16

## The defect

`build_program` decided two things per track — whether it draws (`render_track`) and
what reaches the mix — with **one** boolean, and computed the audio solo from
`TrackKind::Audio` alone:

```rust
let has_audio_solo = tracks
    .iter()
    .any(|track| track.kind == TrackKind::Audio && track.state.solo());
```

A **video track's own soundtrack** reaches the same mix. So soloing a voice left the
video clip's sound playing underneath it: the isolation a person asked for was
partial, and nothing on screen said so. The picture was right, the meter was right
(the video track's row was metered, from the previous round), and the mix was wrong.

## Why one flag could not be fixed by editing the rule

Two questions, not one:

- *does this track contribute a picture?* — governed by **mute** (audio tracks) and
  **visible** (visual tracks), plus the visual solo;
- *does this track reach the mix?* — governed by **mute**, the **audio** solo, and
  whether the track can carry sound at all.

My first attempt folded them into a single `render_track` and broke five tests at
once, including ones about library sources and playback preparation. The reason is
worth recording, because it is not obvious from the diff: making an audio track
answer the **visual** solo (`matches!(visual kinds) && ...`) gave every audio track
`render_track = false`, which sent it down the "sound only" path — and that path
only knew how to push a *video* clip's soundtrack, so audio tracks were dropped from
the mix entirely.

Fix:

```rust
let visual_solo_holds = !obeys_visual_solo || !has_visual_solo || track.state.solo();
let audio_solo_holds  = !carries_sound[index] || !has_audio_solo || track.state.solo();
let render_track = fires && visual_solo_holds;
let render_audio = fires && audio_solo_holds;
```

`!obeys_visual_solo` and `!carries_sound[index]` mean **a track only answers a solo
it can answer**. Writing either as `condition && (...)` is the de Morgan error that
produced the five failures, and it is now called out in the comment.

`add_clip` gained `render_audio`: a track whose picture is off but whose sound is on
still pushes its `AudioClip`, and the reversed-clip rule stays in one place because
that arm repeats the same `!reversed && media_with_audio.contains(...)` predicate.

## Proving it

`an_audio_solo_silences_a_video_tracks_soundtrack` builds a video clip with sound
and an audio track, asserts one clip reaches the mix, solos the audio track, then
asserts **nothing** reaches the mix and the picture is still one clip.

**Proven red** by restoring the audio-kind-only solo:

```
a soloed audio track must silence the video track's soundtrack; 1 clip(s) still reach the mix
```

## Two more defects found while doing this

- **A `#[test]` attribute was eaten by an earlier edit**, so
  `a_track_fader_and_pan_change_the_mix` had silently stopped running. Clippy found it
  as `function is never used`; the journey and the spec both still claimed the fader
  was covered. Worth noting: a test that stops being a test looks exactly like a test
  that passes.
- **An unrelated unused import** in `project_preview.rs`'s test module, from the
  snapshot-cost lanes.

## Three-host gates at `0b16ae71`

| host | Rust | failed | ignored |
|---|---|---|---|
| macOS | **1 217** | 0 | 33 |
| Debian | **1 216** | 0 | 33 |
| Windows | **1 196** | 0 | 33 |

`check-repo.sh` PASS (1 253 files), `cargo fmt --check` clean,
`cargo clippy -p or_app_bridge --all-targets -- -D warnings` clean.

## Limits

- Solo is still per-track-kind for the picture: a text track soloed does not hide a
  video track's picture, because the two are separate groups. Whether they should be
  is a product question this round did not open.
- Nothing renders a "soloed" badge on the meter rows; the timeline header shows it.
