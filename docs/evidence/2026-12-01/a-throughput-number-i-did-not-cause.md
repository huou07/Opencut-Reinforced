# A throughput number I did not cause

**Date:** 2026-12-01
**Row:** `export-throughput`, reading 188 fps against a baseline of 285 fps (0.66× of baseline).

## The suspicion, and why it was reasonable

I had changed the export encoder the same day: R25e forces a keyframe every second
(`options.set("g", keyframe_interval_frames(...))`), where a GOP of zero previously let the
encoder choose. More intra frames is more work per frame, so a throughput row reading 0.66×
of its baseline the same day is exactly the shape of a regression I introduced.

## The measurement that settled it

The lane's fixture is **10 frames at 30 fps** (`FramedSoftwareExportWriter::create_with_profile(&path,
WebmVp9Opus, 64, 48, 30, 1)`), so the whole fixture is SHORTER than one second and every
frame is a keyframe either way — the fixture cannot be affected by the change at all. That
made the suspicion testable rather than arguable, so I ran the A/B:

| encoder setting | ffmpeg-export | export-throughput |
|---|---|---|
| `g = 0` (encoder chooses) — sabotage | 58.0 ms best / 60.5 median | **172 fps** |
| `g = 30` (one second, as shipped) | 53.3 ms best / 58.9 median | **188 fps** |

The GOP is not the cause. If anything the larger interval measured marginally SLOWER, which
is noise on a shared host rather than a finding.

## What the number actually is

The baseline is dated **2026-10-18**, five weeks of changes ago, and the row's own floor is
**60 fps**. At 172–188 fps the row passes with roughly 3× margin against the floor it is
gated on; the 0.66 figure is a ratio against an old measurement, not against a budget.

I did not rebase the baseline, and the reason is the lesson of the earlier `command.import`
row: that baseline was rebased only after I had PROVED the old figure measured something
else (the distribution's `ffprobe` at 212 shared libraries instead of the shipped helper at
ten). Here I have no such proof — I have a stable reading and an old number. Rebasing on
"it is probably fine" would make the row stop meaning anything, which is the failure this
project has already recorded once.

## What is recorded instead

- The A/B, so the next reader does not repeat it.
- The fixture's shape, because a 10-frame fixture cannot measure a one-second GOP and a
  future change that assumes it can would be measuring nothing.
- The fact that the ratio is against 2026-10-18 and the gate is 60 fps.

Still open: whether 285 fps was ever achievable on this host. Answering it needs the code
from that date built and measured, which is a bisect rather than a guess.
