# A real 1080p export through the session

**Date:** 2026-12-02
**Question:** every end-to-end builder in this repository uses generated fixtures — colour bars,
`testsrc2`, a 16×16 probe file. Has a real piece of 1080p H.264 footage been carried through a
project, a session and the encoder, and has the DELIVERED file been checked?

The builders prove the pipeline; they do not prove it against a file with real motion, real
compression and real audio. Those are different inputs.

## Driven by hand, published verbs only

    or project create --file p.orproj --name R2
    or media add --project p.orproj --source /home/huou07/bench1080.mp4
      → recorded container duration 12/1  (ffprobe says 12.000000)
    or timeline add-track --project p.orproj --kind video
    or timeline insert-clip ... --at 0/1 --source-start 0/1 --duration 12/1
    or timeline set-frame-rate --project p.orproj --rate 30/1
    or session serve --file p.orproj --descriptor s.json
    or export start --attach s.json --destination out.mp4 --profile mp4

    1.521 s wall for the submit, 15 187 583 bytes out

## What the file holds

    $ ffprobe -count_frames out.mp4
    codec_name=h264  width=1920  height=1080  nb_read_frames=360
    audio: codec_name=aac  channels=2

    $ frame 180 → cb547e64…   frame 181 → 37f2a874…

360 frames at 30 fps is the twelve seconds the clip was placed for. Two ADJACENT frames hash
differently, so the picture moves — a still-image export would pass a frame count and fail this.

## What it took to get here, and why that is the finding

Three attempts failed first, and each failure was informative rather than a defect:

1. `crates/or_media/tests/fixtures/big_buck_bunny_1080p_h264_aac.mp4` — a **half-second** excerpt,
   which the fixtures README documents precisely. My assumption that "1080p" meant "long enough for
   a four-second clip" was wrong, and the engine said so in the sentence added earlier today: `a clip
   cannot use more of its source than the source has`.
2. `export start --project` is refused: the verb takes `--attach`, because an export needs the
   encoder that lives in a running session.
3. The first real attempt at a 12 s clip worked on the first try once the file was long enough.

**The new refusal earned its place immediately**: distinguishing "your file is shorter than you
think" from "your envelope is malformed" is what made failure 1 a two-second correction instead of a
hunt.

## What this does NOT claim

- **Speed is not claimed from this.** 1.521 s is the time for `export start` to return with the job
  submitted, not the encode; the budget row (`ffmpeg-export`, 1500 ms) measures something else.
- The audio is whatever the source carries; nothing here asserts the mix is right. The audio
  builders do that with fixtures whose samples are known.
- This ran on the Debian host only, against one 12-second file. The builders remain the portable
  evidence; this is a single real file proving the shape is not fixture-specific.
