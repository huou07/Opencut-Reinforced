# A lossless export is the source, byte for byte

Date: 2026-12-13. Host: Debian (OptiPlex-class, this tree at `beb7c873`).
Question: does the render pipeline change colour on the way from a source file to
a delivered file? A YUV↔RGB matrix or a studio-range assumption would show up as
a few code values per channel, and no lane in this tree measures source against
delivery — `preview_export_parity.rs` compares the preview against the export, so
a matrix error shared by both would pass.

## What was run

A three-second 64x64 source with one solid colour per second, made with the
distribution FFmpeg so nothing in the product is trusted twice:

```
ffmpeg -f lavfi -i color=c=red:s=64x64:r=10:d=1 \
       -f lavfi -i color=c=green:s=64x64:r=10:d=1 \
       -f lavfi -i color=c=blue:s=64x64:r=10:d=1 \
       -filter_complex "[0:v][1:v][2:v]concat=n=3:v=1:a=0[v]" -map "[v]" \
       -c:v ffv1 -pix_fmt yuv420p src.mkv
```

Imported with `or media add`, placed on one video track at the same canvas and
rate (`or timeline set-canvas --width 64 --height 64`, `--rate 10/1`), and
delivered through a headless host:

```
or session serve --file c.orproj --descriptor d.json --json
or export start --attach d.json --destination out.mkv \
   --profile matroska_ffv1_pcm_s16le --json
# succeeded | Encoding 30 frames at 64x64 into /tmp/colour/out.mkv.
```

Both files were decoded to `rgb24` and compared frame by frame.

## Result

```
frames: 30 -> 30
worst per-channel delta: 0
red   frame  0 -> rgb (253, 0, 0)
green frame 10 -> rgb (0, 127, 0)
blue  frame 20 -> rgb (0, 0, 254)
```

Every one of the 30 delivered frames is identical to its source frame after
decoding both with the same tool, so the decode, the 1:1 composite, the FFV1
encode and the container write introduce no colour change at all. The three
blocks are still red, green and blue at the seconds they started in, which rules
out a shifted or reordered delivery as well as a channel permutation.

## The scaled path, measured too

The same project with the canvas raised to 128x128 (so every frame is resampled
2x on the way out) delivers 30 frames whose colours are within ONE code value of
the source at both the centre and the corner of the picture:

```
red   centre rgb (254, 0, 0)  corner rgb (254, 0, 0)
green centre rgb (1, 128, 1)  corner rgb (1, 128, 1)
blue  centre rgb (0, 0, 255)  corner rgb (0, 0, 255)
```

That residue is yuv420p chroma upsampling rounding, not a matrix error: a wrong
matrix or a studio-range assumption moves a saturated primary by tens of code
values, and the corner equals the centre, so nothing is ringing or shifted at the
edge either.

## What this does not prove

- It says nothing about a clip that is ROTATED or GRADED: the pictures here are
  ungraded, deliberately, because this receipt is about the colour path and not
  about a grade.
- It says nothing about a lossy profile. `mp4_h264_aac` is a generation by
  definition; the same three-colour project delivered through it was not measured
  here.
- It is a measurement, not a lane. The command sequence above is the reproduction;
  a lane would have to build the source inside the test, which `or_media`'s writer
  can do but which no test does today.
