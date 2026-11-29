# A muted track that still counted

Date: 2026-11-29

## The defect

`content_end` is the project's length: what the export encodes, where the viewer's playhead
stops, and what a delivery's frame count is computed from. It advanced like this:

```rust
*content_end = Some(content_end.map_or(end, |current| current.max(end)));
if !render_track && !render_audio {
    return Ok(());
}
```

The advance came **before** any judgement about the clip. So every clip on every track
extended the content, whether it drew a picture, made a sound, or was on a track a person had
hidden or muted.

The visible consequence: mute a track, then drag a long clip past the end of everything else.
The export came back with seconds of background after the last frame anybody could see. The
frames were not wrong — they were exactly the background the render was asked for — only
unasked for. That is why no picture lane noticed: every pixel was correct.

## Why the obvious fix is wrong

The first attempt gated the advance on `render_track || render_audio`. Both flags are per
TRACK, and whether a track's clip contributes depends on the CLIP:

| clip | `render_track` | `render_audio` | contributes? |
|---|---|---|---|
| media on a video track, visible, unmuted | true | true | picture **and** sound |
| media on a video track, hidden | false | true | sound only |
| media on an AUDIO track, unmuted | true* | true | sound only |
| text on a text track, muted | true | false | picture only |
| text on a text track, hidden | false | false | nothing |
| anything on a muted audio track | true* | false | nothing |

\* `visible` is `true` for any audio track by construction, so `render_track` says "this draws"
about a track that has no picture at all.

So the flag pair cannot answer the question. The fix takes the answer from what the arms
actually PUSHED:

```rust
let pushed_before = (video_clips.len(), text_clips.len(), audio_clips.len());
… the match …
if (video_clips.len(), text_clips.len(), audio_clips.len()) != pushed_before {
    *content_end = Some(content_end.map_or(end, |current| current.max(end)));
}
```

Anything else would be a second copy of the pushes' own conditions, and two copies of a rule
disagree.

## Two mistakes made while fixing it, both caught by lanes

1. **A rewrite deleted the sound-only branch** while replacing the guard. `hiding_a_track_leaves_
   its_sound_in_the_mix` went red at once — `a hidden track must not draw a picture` — because a
   hidden video track's clip fell through to the picture arm. Restored verbatim from HEAD.
2. **The new lane's first expectation was wrong.** With the project's ONLY track muted, the
   correct `content_end` is `None`, not 2 s: nothing contributes, so the content is as long as
   nothing. The lane asserted `Some(2 s)` and failed on correct code. It now asserts `None`,
   which is the honest statement of "the 20 s clip is not counted".

## What this does NOT claim

- **Not that an empty project has a zero length.** `content_end` is `Option`, and `None`
  means "nothing here to encode" rather than "zero seconds".
- **Not that the playhead is affected.** The viewer's transport reads the same value, so a
  muted track no longer extends how far it can be dragged — which is the same bug, seen from
  the other side.
