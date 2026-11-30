# A spliced export that measures 3.55×

Date: 2026-12-01
Host: Debian 13, Intel UHD 770.

## What shipped, in the order it was refused and then built

1. **Refused**: decode the old delivery's frames and re-encode them. It saves 16.7 % and costs a
   second lossy generation (worst delta 9, cumulative). Reverted.
2. **Priced, then shipped**: copy the compressed PACKETS. ~0.07 ms per copied frame against 6.995 ms
   to render and encode one, and the bytes are the source's own — no generation at all. The
   primitive is `or_media::copy_packets_until`.
3. **Refused**: a `continue_after_prefix` CONSTRUCTOR on the writer. The writer stages into a new
   file and publishes by renaming over the destination, so it would have appended into its staging
   file and then renamed it over the prefix it claimed to continue. Reverted before it shipped.
4. **Shipped**: `FfmpegExportWriter::copy_prefix_from`, which writes the prefix into the writer's
   OWN open muxer. Same reason, other way round.
5. **Shipped**: `export_program` asks the plan for the first dirty frame and calls it.

## Measured end to end

```
OR_SPLICE_COST full=177ms spliced=50ms prefix_frames=240 total_frames=300 speedup=3.55x
```

A 300-frame delivery, with the first 240 frames copied as packets out of the previous delivery and
only the last 60 encoded: **177 ms → 50 ms, 3.55×**, and the file still holds all 300 frames.

That is the honest number for *this* fixture — a 20 % change to a 300-frame project. The saving is
proportional to the reusable share rounded down to a GOP boundary, so a project where one title moved
and everything else is unchanged approaches the full 99 % the per-frame price implies, and a project
where every frame changed gets nothing.

## Three lanes, and what each one is for

| lane | claim | why the other half is not enough |
|---|---|---|
| `a_copied_prefix_is_the_same_frames_the_source_held` | every copied PACKET frame is the source's own bytes | — |
| `a_writer_that_copied_a_prefix_and_encoded_the_rest_matches_a_straight_export` | prefix + fresh encode is a whole file | the copy alone does not prove a file can be finished |
| `an_unchanged_prefix_is_copied_rather_than_rendered` | the EXPORT path takes the branch | the writer working does not mean `export_program` calls it |

Each has a proven-red mutant: copying one packet past the boundary (`left: 32`), copying past the
keyframe (`if at > start + 3`), and disabling the branch in `export_program` entirely.

## Four defects found by running, not by reading

- **The time-base arithmetic was inverted.** `frames = timestamp · tb.0 / tb.1 · rate.0 / rate.1`;
  the first version multiplied by `tb.1`, so a millisecond time base multiplied by 1000 instead of
  dividing. A probe printing `time_base=1/1000 pts=1000` for frame 30 is what exposed it, after two
  lanes had already failed for unrelated reasons.
- **A prefix ending at keyframe zero was answered as an empty prefix.** `Some(CopiedPrefix { frames:
  0 })` is a file with no first frame; the lane asserting `frames > 0` caught it.
- **The first fixture was 30 frames**, whose only keyframe IS zero, so it could never exercise a
  splice. A 90-frame fixture has keyframes at 0, 30 and 60.
- **The reuse lane's first version changed only the SECOND export's length.** The plan compares frame
  counts, so every frame read as dirty and the copy correctly answered "no prefix" — the product was
  right and the lane was wrong.

## What is NOT claimed

- The 3.55× is one fixture on one host in a release build.
- The splice is granular to a GOP. A change in the middle of a one-second group re-encodes that whole
  group; the interval is why the bound is one second rather than the whole file.
- Audio is not copied: the writer's audio stream is added fresh, so a spliced delivery's audio is
  encoded from the head, which is correct and is why the saving is video-only.
