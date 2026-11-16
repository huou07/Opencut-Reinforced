# Gain and pan that move over time

Date: 2026-11-17
Matrix row: audio graph (`PARTIAL` → the automation gap closed)

## What was missing

`AudioSettings` had a fixed `gain_millidecibels` and a fixed `pan_basis_points`.
A fade is a ramp on the ends of a clip and nothing else, so a person who wanted a
voice to duck under a line, or a pan to follow a car across the frame, had no
control at all — only a level that applies to the whole clip.

The pieces already existed and were unused for audio: `KeyframeTrack` samples a
sorted list of `Keyframe { at, value, easing }` with the nearest value held before
the first and after the last, and `KeyframeEasing` already interpolates six ways
for the visual channels.

## The shape

```rust
pub struct AudioSettings {
    …
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gain_automation: Option<KeyframeTrack>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pan_automation: Option<KeyframeTrack>,
}
```

**Automation is a change over the fader, not a replacement for it.** A curve that
sits at 0 dB adds nothing to the level the clip already had, so lowering a clip
still lowers the whole phrase it contains. A lane pins this byte for byte.

**Time is an offset from the clip start**, so a trimmed clip's curve travels with
the picture it was drawn for rather than with the file it came from. `Keyframe.at`
already means that for the visual channels.

**Evaluated per sample, not per block.** A 10 ms mix block is 480 frames; a level
that steps once per block clicks audibly on a fast move. `process_audio_clip`
already walked frames for its fades, so the curve rides the same loop.

## The defect this round introduced, and the lane that caught it

The first version computed the frame's automation time from the frame index alone:

```rust
fn frame_time(frame: usize) -> RationalTime {
    RationalTime::new(samples, 48_000)
}
```

That restarts the curve at **every block** — block 5 would sample the curve at
0 ms rather than at 50 ms. `a_curve_gives_the_same_samples_whatever_the_block_size`
failed with `0.47202513 vs 0.5`, and the fix threads the block's own offset in:

```rust
fn frame_time(frame: usize, clip_offset: RationalTime) -> RationalTime {
    RationalTime::new(samples, 48_000)
        .ok()
        .and_then(|advance| clip_offset.checked_add(advance).ok())
        .unwrap_or(clip_offset)
}
```

This is exactly the class the audio-mixer spec already warns about in R3 (block
independence) and R3a (two clocks): a time that looks right for the first block of
a clip and is wrong for every other one. Proven red by restoring the version
without the offset.

## Measured in the delivered file

A 2 s 440 Hz stereo tone, FFV1+PCM mkv, exported through the real release
exporter, `max_volume` in 100 ms windows (`ffmpeg -af volumedetect`):

| time | with `--gain-curve 0:0,1:-12000,2:0` | control (curve cleared) |
|---|---|---|
| 0.05 s | **−21.7 dB** | −21.1 dB |
| 0.5 s | **−27.1 dB** | −21.1 dB |
| 0.95 s | **−32.5 dB** | −21.1 dB |
| 1.5 s | **−25.9 dB** | −21.1 dB |

The control is flat at every sample, which is what makes the first column evidence
rather than coincidence: the only difference between the two runs is the curve.

The dip reads −11.4 dB relative to the start rather than the −12 dB the curve
states, because a 100 ms window centred before 1.0 s does not sit at the curve's
minimum; the shape, not the single number, is the claim.

## CLI

`timeline set-clip-audio --gain-curve "0:0,1:-6000,2:0"` and
`--pan-curve "0:-10000,1:10000"`, both in `seconds:value` pairs with the value in
the parameter's own unit (millidecibels, basis points), plus valueless
`--clear-gain-curve` / `--clear-pan-curve`. Two refusals, both verified against the
real binary:

```
--gain-curve cannot have two points at the same time
--gain-curve values must be -96000 to 24000
```

A curve that doubles back has no single value at that moment; choosing one would be
inventing behaviour rather than validating input.

## Rust quality note

`AudioSettings` lost `Copy` when it gained a `Vec`-holding field, which is the
correct consequence rather than a nuisance. Three places were moving it out of a
shared reference and now clone; the hot path does **not** — `process_audio_clip`,
`ClipDsp::process`, `Equalizer::process` and `Compressor::process` all take
`&AudioSettings`/`&EqSettings`, so the audio callback pays no allocation for
settings it only reads. That is why the change is a borrow at the call site rather
than a clone inside the loop.

## Limits

- Automation exists on **clips**. Track-level and master automation are the next
  slice; the fader and pan on a track are still fixed values.
- The inspector has no curve editor for audio yet: the CLI writes and reads the
  curve, and the saved project round-trips it, but a person cannot draw it in the
  panel. That is a UI gap, not a mixer gap, and it is recorded in the matrix.
## Three hosts

| Host | `or_audio` | `or_core` | whole workspace |
|---|---|---|---|
| macOS M5 | 46 passed | 571 passed | **1 227 passed / 0 failed / 35 ignored** |
| Debian i5-13500T | 45 passed | 571 passed | — |
| Windows Core 5 120U | — | — | **1 206 passed / 0 failed / 35 ignored**, log's first line `a4661613` |

Debian reports one fewer `or_audio` test than macOS, which is an existing
platform-conditional lane rather than a gap. The Windows log's first line was read
before the count was accepted: an earlier round recorded a gate whose log named a
revision the host was not on.
