# An image sequence, and the lane that proved nothing

Part G lists image sequences (PNG, TIFF, EXR) as a target. PNG was already in the
build and already in the tree — `or_render` uses the same encoder for MotionScene
stills — so this is one writer and one profile, not a rebuild.

## The shape that is different

Every other profile writes **one file**. A sequence writes **a folder of files**,
and that changes two things:

- **Publication** is a directory rename, not a file rename. Frames go into a
  staging folder beside the destination and the folder is moved once at the end.
  A cancelled or failed export leaves nothing where a person would look for a
  sequence — which is the property the lane below is about.
- **The frames must be lossless RGBA.** An image sequence is what a compositor, a
  grade or a matte pass consumes, and none of those survive a lossy codec or a
  dropped alpha channel. The renderer is therefore asked for `Packed` pixels
  rather than the NV12 planes a hardware encoder would take; reaching for NV12
  would silently discard the alpha the format exists for.

`PngSequenceExportWriter` refuses a destination that is an existing **file**, and
refuses a folder that already holds something, because mixing a new export into an
older one changes what the sequence *is* without saying so.

## Measured on the 10-minute project

`/Users/meomeo/Movies/17.orproj`, 18 000 frames, 1920×1080, 30 fps:

| profile | seconds | fps | output |
|---|---|---|---|
| MP4 / H.264 / AAC | 66.215 | 271.8 | 170 607 474 bytes |
| WAV / PCM S16LE | 1.035 | — | 115 200 078 bytes |
| **PNG sequence** | **72.221** | **249.2** | **18 000 PNGs, 3.4 GB** |

Verified on disk, not from the writer's own count:

- `ls project.png | wc -l` → **18000**, `frame_000001.png` through
  `frame_018000.png`, no gaps.
- `ffprobe frame_000001.png` → `codec_name=png, pix_fmt=rgba, width=1920,
  height=1080`.
- The IHDR byte says colour type **6** (RGBA) at bit depth 8.

The 3.4 GB is the honest cost of lossless 1080p: 191 KB per frame, where the MP4
averages 9.5 KB. An image sequence is an interchange format, not a delivery one,
and the size is what it buys.

## The lane that proved nothing, and how it was caught

`a_sequence_that_never_finishes_publishes_nothing` asserted that the destination
folder does not exist after a writer is dropped without `finish`. That assertion
**held with the cleanup deleted**, because the destination does not exist until
`finish` renames the staging folder into place — the rename is the publication, so
the destination was absent for a reason unrelated to the cleanup.

What a cancelled export actually leaks is the **staging folder**. The lane now
counts `.or-sequence-*` siblings beside the destination, and the mutant fails with

```
a cancelled sequence must not leave staging frames behind: [".sequence.or-sequence-66745"]
```

That was the second vacuous lane this mission has produced (after the transition
rotation lane in `3077facf`), and both were caught the same way: run the mutant and
check that the test actually goes red.

The first version of the strengthened lane then failed for a second, unrelated
reason — it counted a sibling belonging to a *different* test, because all five
lanes shared one scratch parent. Each lane now gets its own parent directory, which
is the fix that makes the count mean what it says.

## One rule that was too strict

`create` first refused any destination containing a dot, reasoning that a folder
needs no extension. That is wrong: `episode-01.png` is a legal folder name, and it
made a benchmark destination the CLI accepted unopenable by the writer — two rules
disagreeing where nobody can see it. The guard is now "not an existing file".

## Surfaces

| surface | state |
|---|---|
| Domain | `ExportProfile::PngSequence`, plus `writes_directory()` and `carries_audio()` |
| Writer | `or_media::PngSequenceExportWriter` in `crates/or_media/src/sequence_export.rs` |
| Bridge | `export_png_sequence`; the destination check accepts a folder for this profile and still demands a suffix for a file |
| CLI | `--destination DIR.png` selects it; `--profile png` (aliases `png_sequence`, `sequence`) names it |
| Benchmark | `OR_PROJECT_BENCH_PROFILE=png` |

## What this does not do

- **No audio.** A sequence is frames; a stem is sound. Joining them would need a
  third contract and neither tool that consumes a sequence expects an audio file
  beside it.
- **No TIFF or EXR.** Neither encoder is in the pinned build —
  `or export formats` reports what is — so offering them would be offering an
  export that fails at the encoder.
- **No frame-range UI.** The dialog does not offer a sequence yet, and a person
  exporting one probably wants a range rather than all 18 000 frames.
- **No resumable sequence.** A cancelled export discards its frames by design; a
  resume would need to know the frames match the timeline revision it started on.
