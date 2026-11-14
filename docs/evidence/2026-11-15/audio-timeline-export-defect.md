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
