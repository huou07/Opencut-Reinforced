# The animation gap the parity lanes left, closed where the sampler lives

Date: 2026-11-15. Revision before this round: `426eb2ed`.

## The gap, as it stood for a week

The renderer's parity lanes compared **two output layouts of one composition**,
and the animation lane compared a keyframed opacity at one intermediate value.
Neither could catch the class of defect the mission's §4 names first — "animation
at many times, not only the first or last frame" — because both were looking at
the compositor, and the sampling happens **above** it, in
`animated_settings` (`crates/or_app_bridge/src/preview.rs`):

```rust
fn animated_settings(
    animation: &ClipAnimation,
    transform: Transform,
    opacity: Opacity,
    timeline_start: RationalTime,
    time: RationalTime,
) -> (Transform, Opacity) {
    if animation.is_empty() {
        return (transform, opacity);
    }
    let elapsed = time
        .checked_sub(timeline_start)
        .unwrap_or(RationalTime::zero());
    animation.sample(transform, opacity, elapsed)
}
```

Three defects pass every lane in `preview_export_parity.rs` and
`effect_golden_frames.rs` but fail these two:

1. **Sampling timeline time against keyframe offsets.** `elapsed = time` instead
   of `time - timeline_start`. A clip at 0 s animates correctly and every other
   clip either snaps to its last value or holds still — the same shape as the
   audio clock confusion of this mission, one layer up.
2. **Ignoring the animation entirely** and drawing the clip's static values,
   which makes a "keyframed" clip look identical to an unanimated one.
3. **Sampling once per clip rather than per frame**, which makes the first frame
   the whole animation.

## The test that is now the claim

- `a_keyframed_clip_draws_a_different_transform_at_each_keyframe` — a 2 s ramp
  from 0 to 500 milli-canvas on a clip starting at **10 s** reads **0** at the
  clip's start, **250** one second in, **500** at the end, and the first two are
  asserted to differ. A sampler reading static values fails at 250; a sampler
  reading timeline time fails at 0.
- `a_keyframe_is_an_offset_from_the_clip_start_not_a_timeline_time` — a 2 s
  opacity ramp on a clip starting at **120 s** reads **0** at the start and
  **5 000** one second in. The 120 s start is deliberate: it is larger than every
  keyframe time, so a timeline-time comparison cannot accidentally land inside
  the ramp.

## Proven red

Replacing the subtraction with `let elapsed = time;`:

```
a_keyframe_is_an_offset_from_the_clip_start_not_a_timeline_time ... FAILED
a_keyframed_clip_draws_a_different_transform_at_each_keyframe ... FAILED
  assertion `left == right` failed: the clip's own start is the first keyframe whatever time the clip sits at
    left: 10000
   right: 0
  assertion `left == right` failed: the first keyframe must hold the clip's opening position
    left: 500
   right: 0
```

## Where the claim is recorded

`docs/specs/components/renderer/spec.md` gained **AC12a** — animation is sampled
in clip time, two samples inside one clip must differ, and a moved clip carries
its animation — with a test-mapping row naming both lanes.

## Limits

- These are sampler lanes, not pixel lanes: they prove the transform and opacity
  the renderer receives, not that the GPU drew them. The pixel side is covered by
  the effect and transition lanes; a full keyframed-clip **golden frame** at two
  times (two PNGs compared against stored expectations) is still missing, and is
  the next honest step rather than something this page claims.
- Easing is exercised here only through `Linear`. The six curves have their own
  lanes in `crates/or_core`.
