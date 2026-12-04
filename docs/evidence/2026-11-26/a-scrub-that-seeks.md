# A scrub that seeks instead of walking

Occurred: 2026-11-26, Debian host (i5-13500T), measured on `or_media` at
`e92d0854` with `LD_LIBRARY_PATH=$HOME/or-build/ffmpeg-8.1.3-install/lib`.

## What was wrong

`VideoDecodeSession::frame_at` treated a discontinuity as a target EARLIER than
the last request:

```rust
let discontinuity = self.last_request.is_some_and(|previous| target < previous);
if !self.still_image && (self.last_request.is_none() || discontinuity) {
    self.seek(target)?;
}
```

Everything else decoded forward. That is right for playback, which asks for one
frame at a time, and it is what the existing lane pinned — `seeks` stayed at 4
after a two-second forward jump. It is wrong for a scrub: dragging the playhead
five seconds forward decoded every frame in between to present one picture.

Measured through the crate's own session API (throwaway probe, not committed):

```
OR_DECODER_FORWARD_JUMP seeks=0 walked=119 presented=5/1
```

119 frames, 143 ms, for one picture — on a six-second fixture. A two-hour
recording would take minutes for the same gesture.

## Why it was not a one-line change

Making every forward jump seek is worse on some sources. A seek lands on the
keyframe at or BEFORE its target, so what it costs depends on how often the
source puts down a keyframe, and the decoder cannot see that count:

| source | keyframes | seek cost | dense-GOP seek cost |
|---|---|---|---|
| `long720_h264_aac.mp4` | 1 per 144 frames | 42.8 ms | — |
| `dense_gop.mp4` (same content, `-g 24`) | 1 per 24 frames | — | 10.3 ms |

A walked frame costs about 1.0 ms on both, so the break-even is 10–52 frames.
And the sparse figure is not the whole story: after a 42.8 ms seek the session
STILL had to decode 122 frames to reach the target, against 119 for walking. On
that source a seek buys nothing at all.

## What ships

1. **The stream's declared frame rate decides, before any frame is decoded.**
   `stream.avg_frame_rate()` is stored on the session; a jump spanning more than
   `FORWARD_WALK_LIMIT` (12) frames seeks outright, and wastes nothing.
2. **The limit learns.** `seek_walk_frames` records how many frames the last
   corrective seek still had to decode, and the next decision adds that to the
   limit — so a sparse source stops paying for fruitless seeks and a dense one
   keeps taking them.
3. **A rate verdict is final.** The decoded-frame count is only consulted when
   there is no rate to reason about; otherwise the count would override a
   decision the rate had already made correctly (this was a mutant that failed).
4. **Sequential playback never seeks.** A one-frame step never reaches the limit.

Measured after the change (same probe):

```
sparse forward_5s_us=133474 decoded=122 seeks=1   round 1
sparse forward_5s_us=126108 decoded=120 seeks=0   round 2 (learned)
dense  forward_5s_us=10698  decoded=2   seeks=1
dense  forward_5s_us=9696   decoded=2   seeks=1
steps30_us=30675 decoded=30 seeks=0                (playback)
```

The dense source's five-second jump went **143 → 10.7 ms**; the sparse source
pays one seek, learns it bought nothing, and walks from then on.

## Lanes

| lane | asserts |
|---|---|
| `a_forward_jump_seeks_before_walking_every_frame` | a five-second jump takes exactly one seek, and still presents `5/1` |
| `a_seek_that_still_walked_teaches_the_next_jump_to_walk` | the second identical jump takes none — the recorded cost raised the limit |
| `a_one_frame_step_never_seeks` | thirty one-frame steps keep `seeks == 0` and never present a frame after the time they asked for |

## Mutants

| mutant | result |
|---|---|
| `judged_by_rate = false` (the count overrides the rate) | `a_seek_that_still_walked…` **RED** |
| `seek_walk_frames = Some(0)` (nothing is learned) | `a_seek_that_still_walked…` **RED** |
| `frames > u64::MAX` (never seek on a rated stream) | both jump lanes **RED** |
| seek only when the target is behind the last request | both jump lanes **RED** |

## What this does NOT establish

- The break-even numbers come from ONE host and one codec (H.264 software
  decode). A hardware decode path, or a codec whose seeks are much cheaper,
  would move them; the limit is a starting guess and the learning step is what
  makes it safe, not the constant.
- `avg_frame_rate` is a container MOYENNE, not the exact per-frame cadence. A
  variable-frame-rate source can therefore be off by a frame or two at the
  boundary — the lane only requires that a five-second jump, which is 120 frames
  against a limit of 12, seeks.
- Nothing here bounds how far a seek must walk when the keyframe interval is
  enormous; the learning step makes the SECOND jump cheap, the first is paid.
- The probe used a throwaway example binary that is not in the tree; the numbers
  are reproducible from the lanes, which print the same counts.
