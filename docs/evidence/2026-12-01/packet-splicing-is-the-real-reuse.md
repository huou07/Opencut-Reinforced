# Packet splicing is the real reuse

Date: 2026-12-01
Host: Debian 13, Intel UHD 770.

## Where this started

The previous page refused frame-level reuse *through decode-and-re-encode*, because a decoded frame
is a second lossy generation (worst delta 9, cumulative). That refusal was correct and it was also
incomplete: it refused ONE implementation of reuse and left the question open.

## The measurement that changes the answer

The writer already muxes — `drain_video_packets` calls `packet.write_interleaved(&mut output)` — and
`format::input(path)` is already a dependency the probe path uses. So a third reading exists: **copy
the compressed PACKETS** from the previous delivery into the new file. No decode, no encode, no
second generation.

Probed before building anything:

```
PROBE_PACKETS packets=90 keyframes=1 at=[0]
```

A file this build wrote carries **8 keyframes in 96 frames** (`/tmp/bh/out.mp4`), because R25e sets a
one-second GOP. So the boundaries a splice needs are there.

The cost of a full remux of that file, through the same FFmpeg this product ships:

```
ffmpeg -y -i /tmp/bh/out.mp4 -c copy /tmp/seg/copy.mp4
real 0m0.007s
```

**7 ms for 96 frames ≈ 0.07 ms per frame**, against 6.995 ms to render and encode one.

## The arithmetic

| approach | cost per reused frame | quality |
|---|---|---|
| render + encode | 6.995 ms | the reference |
| decode + encode (refused 2026-11-30) | 5.824 ms — saves 16.7 % | **one lossy generation, cumulative** |
| **copy the packets** | **~0.07 ms — saves ~99 %** | **bit-identical for every copied packet** |

The path I refused was both the *worse* one and the *only* one I had priced. Packet copying is two
orders of magnitude better and has no quality argument against it, because the packets are the same
bytes.

## What it requires, and what it cannot do

A splice is only legal at a **keyframe**, which is why the GOP decision (R25e) mattered: without it
the boundary would be wherever the encoder felt like putting it. The shape is:

1. find the first frame the plan calls dirty;
2. round DOWN to the keyframe at or before it;
3. copy every packet before that keyframe from the previous delivery;
4. re-encode from that keyframe onward;
5. the copied span is identical to a straight render's, because it is the same bytes.

**It cannot copy a span that does not start at a keyframe**, so its granularity is one GOP. With a
one-second interval that is at most 1 s of re-encoded frames per edit — exactly the bound R25e was
chosen for.

## What is NOT claimed

- Nothing is implemented yet. This page prices and specifies the work. The previous attempt shipped
  wiring before its lane existed and had to be reverted; the lesson recorded there was to price
  first, so this time the price comes before the code.
- The 0.07 ms is a remux of a file already in the page cache, not a splice with an encoder running
  alongside. A real splice also pays the re-encode from its keyframe onward.
- The bit-identity claim covers COPIED packets. Frames after the keyframe are re-encoded and differ
  from a straight render exactly as much as any encoded output does — the honest boundary of the
  claim, and the reason granularity matters.
