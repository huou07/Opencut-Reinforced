# 2026-11-15 — only the clip at 0 s was audible: the cached export mixer read the wrong clock

Date: 2026-11-15
Host: macOS M5, real pipeline (`export_project_benchmark`, the same
`export_program` the Export dialog starts)
Revision before the fix: `a866dc05`; fixed in `079e1b83`, pinned by `b0398326`

## What OR Assistant reported

A 317 s film with 46 scenes, 124 narration cues, a music bed and 124 subtitle
clips exported to MP4 **played only the cue that starts at 0 s**. The preview
played the whole narration. The assistant worked around it by mixing the entire
soundtrack outside OR into one `final_mix.wav` and placing that single file at
0 s — which is exactly the workaround the mission forbids, because it collapses
124 editable clips into one object.

The assistant's own note in `videos/bai-toan-83-5phut/build/mix.mjs`:

> in this build the exporter mixes only the audio clip that starts at 0 s — clips
> placed later (or on a second track) are silent in the MP4 even though the
> timeline shows them. Verified by exporting a clip alone at 0.0 / 0.5 / 2.0 s:
> only the 0 s one is audible.

That diagnosis was correct and the measurement behind it was correct. The root
cause it could not see is in the code.

## Reproduction (independent fixture, before touching anything)

Eight 0.5 s sine tones at distinct frequencies, placed at 0 / 0.5 / 2 / 31.9 / 32
/ 32.1 / 60 / 301 s on four audio tracks, exported through the real project
pipeline. Measured RMS at each position in the written file:

| Position | RMS before the fix |
|---|---|
| 0 s | −24.09 dB |
| 0.5 s | −inf |
| 2 s | −inf |
| 31.9 s | −inf |
| 32 s | −inf |
| 32.1 s | −inf |
| 60 s | −inf |
| 301 s | −inf |

The same project exported with `OR_EXPORT_AUDIO=streaming` (the block-by-block
mixer) measured **−24.08 dB at every one of those positions**. So the defect was
not in decoding, not in the filter graph, not in PTS, not in the muxer, and not in
the streaming mixer: it was isolated to one of the two mixers, and the two had
been producing different audio for as long as both existed.

## Root cause

`mix_audio_window_cached` (`crates/or_app_bridge/src/preview.rs`) mixes one block
from pre-decoded PCM. Its chunk lookup was:

```rust
let first = cached.chunks.partition_point(|chunk| chunk.end <= block_start);
for chunk in &cached.chunks[first..] {
    if chunk.timestamp >= block_end {
        break;
    }
    mix_audio_samples(output, clip, block_start, chunk.timestamp, &chunk.samples)?;
}
```

`CachedAudioChunk::timestamp` and `::end` are **source time inside the media
file**. `block_start` and `block_end` are **timeline time**. The two clocks
coincide only for a clip whose `timeline_start` is zero, which is why every test
in the tree passed: they all placed their clip at 0.

For a clip at 60 s the bisection asked "which chunks end after timeline 60 s?" and
every chunk of the clip (source 0..1.2 s) answered "I ended long ago", so the
slice was empty and the clip mixed silence. The defect scales silently: the more
clips a timeline has and the further from zero they sit, the more audio
disappears, and nothing reports it.

## The fix

Map the block window into the clip's own source clock before the lookup, which is
the exact inverse of the mapping `mix_audio_samples` applies per chunk:

```rust
let overlap_start = block_start.max(clip.timeline_start);
let overlap_end = block_end.min(clip_end);
let source_from = clip.source_start + clip.playback_rate.apply(overlap_start - clip.timeline_start);
let source_to   = clip.source_start + clip.playback_rate.apply(overlap_end   - clip.timeline_start);
let first = cached.chunks.partition_point(|chunk| chunk.end <= source_from);
for chunk in &cached.chunks[first..] {
    if chunk.timestamp >= source_to { break; }
    mix_audio_samples(output, clip, block_start, chunk.timestamp, &chunk.samples)?;
}
```

This also fixes the clip's own trim: a clip whose `source_start` is 2 s now
bisects the source range `2 s…`, not `0…`, which the old code got right only by
accident on a zero-position clip.

## Verification after the fix

Eight-tone fixture, same export command:

| Position | RMS after | Expected |
|---|---|---|
| 0 s | −24.09 dB | tone |
| 0.5 s | −24.09 dB | tone |
| 2 s | −24.09 dB | tone |
| 31.9 s | −21.87 dB | three overlapping tones sum |
| 32 s | −19.83 dB | summing |
| 32.1 s | −19.32 dB | summing |
| 60 s | −24.09 dB | tone |
| 301 s | −24.09 dB | tone |
| gap 120 s | −inf | silence |

Every clip audible at its exact position, the overlap cluster summing as mixed
audio should, gaps still silent.

## The production shape

A rebuilt 124-cue project (cues 1.2 s each, gaps 0.35–1.2 s, spanning 236 s) plus
a ducked music bed, exported through the same pipeline:

- `audio=124` clips in the program, **124/124 audible**, none silent.
- First cue 0.00 s, last cue 234.80 s.
- Assemble cost: **124 separate inserts in 2.3 s** (19 ms per clip) — the
  editable timeline costs less than the flat bake it replaced.

## Ducking, gain and fades survive as separate clips

A second project with 12 voice clips, one cue at −6 dB and one with 300 ms fades,
and the music bed ducked −12 dB under the voice track:

- Export measures the −6 dB cue at **−29.11 dB** against **−23.82 dB** for its
  neighbours: the per-clip gain reached the file.
- The ducked bed measures **−24.09 dB in every gap** and the split is exact: 12
  ducked segments under voice and 12 at unity in the gaps, cut at the true voice
  boundaries (`apply_timeline_clip_duck` splits the music clip rather than
  automating gain, so this is six real clips each side).
- Voice track still holds **12 separate clips**; nothing was flattened.

## Tests

| Test | What it pins |
|---|---|
| `a_clip_placed_later_on_the_timeline_is_audible_in_the_cached_mixer` | A clip at 60 s fills the block covering it and stays silent before it. **Proven red** against the pre-fix code (`left: [0.0, 0.0, 0.0, 0.0]`, `right: [0.25, 0.25, 1.25, 1.25]`). |
| `the_cached_and_streaming_mixers_agree_on_a_multi_clip_timeline` | Six clips (back to back, a gap, a 32 s cluster, a 60 s clip) walked through both mixers in 20 ms blocks for a minute, byte-equal at every block, plus a floor on how many blocks carried audio. **Proven red** against the pre-fix code at block 25. |

## Why this is the defect class, not one bug

The failure was possible because **two mixers exist and only one of them has been
compared against the other**. R3 in the mixer spec has always required sample
exactness and independence from block boundaries; it was enforced against a
*single clip at zero*, which is the one input where the two clocks cannot
disagree. The parity test now covers a whole timeline, so a future change to
either mixer's window arithmetic fails immediately.

The same audit found one more defect of the same shape — a caller reading only
page zero of a paged query and reporting the rest missing — described in
[caption-paging.md](caption-paging.md).

## Limits

- Measured on macOS with the software H.264/AAC path (`Mp4H264Aac`). The defect
  was in mixer arithmetic shared by every profile and every platform, and the
  streaming path's numbers are the control that proves it, but no Debian or
  Windows export was re-run for this page.
- The 124-cue project uses synthetic tones, not the assistant's recorded speech.
  Tones are better for this question (a missing clip is a hole in a known
  frequency, not a judgement about speech), but it means this page proves
  *positioning*, not *the recorded performance*.
- `OR_EXPORT_AUDIO=streaming` remains the escape hatch and the control. A project
  whose decoded audio exceeds the 1 GiB cache budget takes the streaming path
  automatically, which is why the streaming path was always correct and the
  caching path was not: the bug lived only in the path that most projects take.

## Second defect in the same pipeline: a windowed decode started without codec history

Chasing the cached/streaming mixer parity claim on the real 542-clip production
found the two paths disagreeing on **4 935 373 of 30 432 000 samples** (16.2 %).
The differences were dither-sized almost everywhere (−73 dB relative in the
worst 40 s window) but spiked to **290 of 32 767** at exactly the video frame
boundaries a mix block begins on — 126 samples over 100, the first at
t = 1.5999 s.

The arithmetic was not at fault. `mix_audio_samples` is shared by both paths, and
the chunk placement is exact. The samples handed to it were different, because
each path decodes its own windows: the cached path decodes a clip once
end-to-end, the streaming path opens a decoder per clip per block and seeks.

A focused probe (a 1600-frame window decoded on its own vs the same span of a
continuous decode) measured the drift directly:

| lead-in before the window | worst difference |
|---|---|
| 0 frames (the shipped behaviour) | 1.164e-1 |
| 512 frames | 7.777e-2 |
| 1024 frames (one AAC frame) | 2.64e-5 |
| 2048 frames | 2.22e-5 |
| 4096 frames | 1.87e-5 |

**Root cause:** `SoftwareMediaDecoder::decode_audio`
(`crates/or_media/src/decoder.rs`) primed a seek with
`parameters.initial_padding().max(parameters.seek_preroll())`. The AAC track of
an MP4 declares `initial_padding` **0**, so the seek landed exactly on the
window's first frame and the decoder emitted that frame with no overlap from the
frame before it. The waveform at every window start was therefore wrong, and a
windowed decode could never agree with a continuous one.

**Fix:** prime with two codec frames derived from the decoder itself
(`decoder.frame_size().max(1) * 2`), taking the larger of that and the
container's declared priming, and discard the lead-in as before. Buffer
arithmetic, timestamps and the `clip_audio` trimming are untouched: the extra
lead-in is consumed by the existing `timestamp < range.start()` skip.

**Measured on a real export** (one AAC clip, `mkv`/FFV1 + PCM, compared against
`ffmpeg`'s own decode of the source):

| path | exact samples of 82 286 | worst error | mean error |
|---|---|---|---|
| streaming, before | 28 995 | 3 873 | 232.7 |
| cached, before | 43 285 | 3 143 | 3.9 |
| streaming, after | 43 414 | **4** | 0.5 |
| cached, after | 43 444 | **1** | 0.5 |

The streaming path — the one a preview and an `OR_EXPORT_AUDIO=streaming` export
use — was the badly wrong one, which is why the assistant's real export (cached)
was close but its preview clicked. **Regression test:**
`crates/or_media/tests/software_decode.rs::an_audio_window_decoded_alone_matches_a_continuous_decode`
(15 block boundaries, each from a fresh decoder, must match one continuous 4 s
decode to within one 16-bit LSB). Proven red against the pre-fix decoder
(`drifted … by 1.1644004e-1`) and green after. Spec: audio-mixer **R3b**.

## Third defect in the same pipeline: the decode trim dropped the samples that straddle a range

With the lead-in in place the streamed export lost its 250 ms buzz, but a
focused export still showed 13 silent frames and 485 before. The remaining
frames were all at clip starts and block boundaries, and the cached and
streaming exports of the 542-clip production still disagreed at 99 samples
above 100 LSB.

**Root cause:** `clip_audio` (`crates/or_media/src/decoder.rs`) trimmed a decode
window to the requested range with `audio_sample_offset(..., true)` at the start
(rounding UP to the next sample) and `audio_sample_offset(..., false)` at the
end (rounding DOWN). Both roundings discard the sample that straddles the range
boundary, and that sample is exactly the one that covers the range's first and
last output frame. The mixer places samples by timestamp, so a frame whose only
sample was trimmed away stayed silent: one hole at each block boundary on the
streaming path (whose ranges end on block boundaries) and one at each clip start
on the cached path (whose range starts are clip starts).

**Fix:** floor at the start, ceil at the end. An internal chunk boundary lands
on the sample grid where the two roundings agree, so this only ever adds the
straddling sample at each end of a range. The mixer's own frame rounding stays a
ceiling, which is correct once every covering sample is present.

**Measured on the 542-clip production, both paths rebuilt from the same tree:**

| pair | differing samples | worst delta | deltas > 100 |
|---|---|---|---|
| before (both defects) | 4 935 373 / 30 432 000 (16.2 %) | 290 | 126 |
| lead-in only | 2 455 stream-only silent frames | 8 738 | 17 397 |
| lead-in + trim | 2 368 938 (7.78 %) | 397 | **99** |
| lead-in + trim + end ceil | 2 353 149 (7.73 %) | 397 | **69** |
| of those, at a clip start, end or block boundary | 0 | | |

**Tests:** `audio_clipping_keeps_the_sample_that_straddles_the_range_start`
(`crates/or_media/src/decoder.rs`, red: `left: 1/48000, right: 0/1`) and
`a_streamed_block_fills_its_first_frame_from_a_real_clip`
(`crates/or_app_bridge/src/preview.rs`, five real block boundaries).
`audio_clipping_handles_mp3_preroll_against_a_fine_grained_range` was updated to
state the new rule instead of the old one it had pinned.

## What is left, and why it is a different mechanism

After both decoder fixes the two mixers agree on the production to 7.7 % of
samples at the 1-LSB level, with **69 samples above 100 LSB** out of 30 432 000,
worst 397. Every one of those 69 sits under a clip whose source is **44.1 kHz**
(`bed.wav`) and is resampled to 48 kHz; none sits at a clip start, a clip end or
a block boundary any more.

A focused probe on that file measured the same thing directly: a 1600-frame
window decoded on its own against one continuous decode differs by up to
2.5e-3 (block 45) and 9.8e-4 (block 90), and the difference is **not** a time
shift — scanning ±3 samples makes it worse, not better. Extending the lead-in
does not help (8 frames, 200 ms of history: still 2.5e-3 and 9.8e-4), because
the residual is the resampler's own phase: the continuous decode's filter has
settled over the whole file, while a windowed decode's has settled over the
lead-in only, and the two settle to slightly different sub-sample phase.

**Classified, not fixed:** a −52 dBFS residual on a music bed, one to two
samples wide at 43 places in 317 s, below the programme's noise floor and far
below the audible click the two fixed defects produced. Closing it would mean
making the resampler's phase deterministic across independent windows (for
example by priming with the resampler's own latency rather than a sample count,
or by decoding 44.1 kHz sources at their own rate and letting the mixer resample
once). It is recorded here as a known, bounded limit rather than silently
tolerated.

## End-to-end result through the product's own UI

`scripts/ui_scenarios/production-export.json` (macOS debug app, 1440x900)
drives the whole claim with no CLI help: open the 317 s per-clip production,
assert `542 clips`, assert the viewer holds a live texture and does not read
`Viewer texture unavailable`, press Export, pick "Keep every pixel", Continue,
and wait for `Export complete`. **PASS**, 14/14 steps, export finished in
80.8 s of wall clock inside the app. The screenshot after the export reads
`• Export complete`, `Duration 317.00 s`, `Timeline 4 tracks • 542 clips`,
`Save state: Saved to disk` and `1920 x 1080`.

Measured on the exported 317 s MP4 (`/tmp/or-real-prod/real317.mp4`,
106 461 683 B, 317.013 s of PCM decoded back out):

| check | result |
|---|---|
| narration clips on the voice track | 248 of 248 audible (none below RMS 200 of 32 767) |
| caption cues with a silent interval | 0 of 124 |
| music bed level every 25 s, 0 … 300 s | 3932 / 3621 / 3788 / 3574 / 4329 / 4018 / 3756 / 3230 / 4088 / 4109 / 3007 / 3206 / 3054 — continuous, no dropouts |
| project still per-clip after the export | 4 tracks / 542 clips, every cue separately selectable |

The same project through the CLI-free path (export benchmark, streaming mixer)
takes 146.2 s for 9 510 frames at 65.1 fps producing 901 MB of FFV1+PCM; the
cached path takes 59 s. Both produce byte-different-but-audibly-identical audio
(the residual 44.1 kHz phase described above).

## Why the same defect cannot recur on the video path

The audio path had to be told about codec history because it decoded a range on
its own. Video does not have that choice: `VideoDecoder::frame_at`
(`crates/or_media/src/decoder.rs`) seeks with `AVSEEK_FLAG_BACKWARD` to the
keyframe at or before the target and then decodes forward, discarding every
frame whose timestamp is still below the target before it hands one back. A
video frame therefore always arrives with the history it was coded against, and
`frame_at` refuses to reuse its buffered frames across a backwards jump
(`let discontinuity = self.last_request.is_some_and(|previous| target < previous);`).
That is why the two defects above were audio-only, and why a search for the same
shape in the video path finds the correct behaviour already in place rather than
a second bug.
