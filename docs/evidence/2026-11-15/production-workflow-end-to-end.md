# 2026-11-15 — the real 317 s production, assembled and exported as 542 editable clips

Date: 2026-11-15
Host: macOS M5, revision after `3f48fd41`
Sources: the assistant's own production folder
`~/Library/Application Support/io.github.huou07.orApp/agent-workspace/videos/bai-toan-83-5phut/`

## What the assistant had to do before this pass

`build/assemble.mjs` laid down **one** audio clip: `build/final_mix.wav`, a
60 863 782-byte flat file mixed outside OR by `build/mix.mjs`. Everything a user
would want to change about the sound was baked into it. The reasons were stated in
the scripts and both were defects:

- `mix.mjs`: "the exporter mixes only the audio clip that starts at 0 s".
  Fixed in `079e1b83` — see [audio-timeline-export-defect.md](audio-timeline-export-defect.md).
- `assemble.mjs`: "`timeline set-text` only reaches the first 100 clips of a
  track", so captions were split across two tracks of 100 and 24. Fixed in
  `558a18e7` — see [caption-paging.md](caption-paging.md).

## The same production, assembled as separate clips

Every input already existed; nothing was re-recorded and nothing was re-rendered:

| Input | Count | Source |
|---|---|---|
| Rendered scenes | 46 | `build/renders/NN.mkv`, 577 MB, FFV1 1920x1080 |
| Narration cues | 124 | `build/narration/cue-*.wav`, 64 MB, per sentence |
| Music bed | 1 | `work/bai-toan-83-5phut/bed.wav`, 63 MB |
| Captions | 124 | `build/narration/captions.srt` |

Assembled through `or` alone, into `/tmp/or-real-prod/real317.orproj`:

```
tracks: [('video', 46), ('audio', 124), ('audio', 248), ('caption', 124)]
total clips: 542
```

- 46 scene clips on V1, end to end, each pinned to 0,0 at natural scale.
- **124 separate narration clips** on A1 at their measured times, each with its
  own source file, so one sentence can be moved, trimmed, re-levelled or replaced
  without touching the other 123.
- 248 clips on A2: `timeline duck-clip` split the bed at every voice boundary, so
  124 segments carry −12 000 millidecibels and 124 carry 0. Exactly 124 ducked
  segments for 124 cues.
- **124 captions on one caption track**, not two.

Cost: **354 CLI calls in 15.6 s** — 46 scene inserts (2.7 s), 124 cue inserts
(12.6 s), the duck, and the caption import. The old path was one insert plus an
offline mix of the whole soundtrack; the editable timeline costs about 15 seconds
more and removes a script, a 60 MB intermediate and the entire class of "the mix
does not match the timeline" problems.

## Export

`export_project_benchmark` on the assembled project, `mp4` / `Mp4H264Aac` /
Quality:

```
bytes=106459349 seconds=35.372 fps=268.9
frames=9510 video=46 text=124 audio=418
out=1920x1080 rate=30/1
```

35.4 s for a 317 s 1080p film, 9510 frames, **418 audio clips mixed** (124 voice +
248 bed segments + captions do not carry audio). The old flat-bake project had
`audio=1`.

## Every cue is audible at its own position

All 124 narration cues probed at their measured start + 300 ms in the written MP4:

```
audible 124/124; silent=[]
first cue 0 ms, last cue 315 466 ms
```

Before the mixer fix this was 1/124.

## The bed ducks under the voice, by the amount asked for

Rendered with the voice track muted so the bed is the only signal:

| Position | RMS |
|---|---|
| Under a narration cue (10 samples) | −34.1 … −31.8 dB |
| In the gaps (10 samples) | −25.3 … −19.7 dB |
| **Measured duck depth** | **11.5 dB** for a requested −12 dB |

The residual half-decibel is the measurement window (200 ms, which includes the
boundary), not the gain: the per-clip gain on the ducked segments reads exactly
`-12000` millidecibels in the project, and the split points sit on the true voice
boundaries.

## The project is still a project

The mission's test is not "does it export" but "can a person change one sentence".
Driven through the CLI against the assembled file:

```
cue #41 at 99.03s dur 2.05s, gap to the next cue 0.13s
moved to 99.12s, dur still 2.05s
trimmed to 1.90s
voice clips still 124
```

One cue moved and trimmed without disturbing its neighbours, and the other 123
clips untouched — which a single flat file cannot do at all.

## A gap the rewrite found: a fresh project has no frame rate

The first run of the rewritten `assemble.mjs` against a project created by
`project create` produced a correct 542-clip timeline that **could not be
exported at all**. `timeline settings` reported `sequence_frame_rate: null` and
`sequence_canvas: null`: creating a project sets neither, the app asks for a rate
when a person makes a project in the GUI, and an assembled project has no such
prompt. Export refuses with `SEQUENCE_FRAME_RATE_REQUIRED` — correctly, since the
frame count is a property of the sequence — and the assistant's script never said
what the rate should be.

The script now states both from `video.config.json` (`30/1`, 1920×1080) before it
places anything, and reports when it had to. Re-run against a brand-new project:

```
sequence: frame rate 30/1
sequence: canvas 1920x1080
audio: 124 narration clips
music: 248 bed segments, 124 ducked -12 dB under the voice
video: 46 clips
captions: 124 cues on one track
```

Export of that fresh project: `rate=30/1 frames=9510 audio=418 seconds=35.230
fps=269.9`, and **124/124 cues audible**. The requirement is now stated in
[export spec](../../specs/features/export/spec.md) R5a and in the workspace's
`docs/export-and-delivery.md`, because the assistant is not the only caller that
can assemble a project and then find export impossible.

## The GUI journey

`scripts/ui_scenarios/production-per-clip.json` (15 steps) opens the assembled
project in the real app and checks the surface a person sees:

```
 3 wait_label   ok    4.9 ms  {"label_regex":"542 clips"}
 4 wait_key     ok    3.8 ms  {"key_regex":"^or-viewer-texture-[0-9]+$"}
 5 expect_absent ok  10.1 ms {"text":"Viewer texture unavailable"}
13 wait         ok    1.1 ms  {"text":"Saved"}
RESULT: OR_UI=PASS
```

The screenshots read (Apple Vision OCR, 1280x800):

- Top bar: `bai toan 83 - per clip • Saved`
- Sequence: `30 fps`, `Duration 317.00 s`, `Timeline 4 tracks • 542 clips`
- V1 lane: `46` clips, showing `01.mkv 02.mkv 03.` …
- A1 lane: `100 / 124` with `cue-h1-01.wav`, `cue-h1-02.wav`, `cue-h1-03.wav`,
  `cue-h2-0…` as separate clip bodies, plus a **Load more** row — the track holds
  124 clips and one page shows 100, which is the paging behaviour R8a describes.
  The paging is a display limit with an explicit control, not a ceiling on what
  can be read or edited.
- A2 lane: `100 / 248` with repeated `bed.wav` segments — the duck split, visible.

## Re-running the script is idempotent

The script clears what it owns before it writes, so a second run on the same
project leaves one of each rather than two:

```
run 1: audio 124, music 248 (124 ducked), video 46, captions 124 on 5da4c76c
run 2: audio 124, music 248 (124 ducked), video 46, captions 124 on 2e026216
tracks after both: [('video', 46), ('audio', 124), ('audio', 248), ('caption', 124)] = 542
```

The caption track id changes because the run removes the old track and imports a
new one; the clip counts do not, which is the property that matters. A retry after
a failed run therefore cannot double the timeline.

## What this proves and what it does not

Proven: the full production shape — 46 scenes, 124 voice clips, a ducked bed, 124
captions, 9510 frames — assembles, exports and reopens entirely inside OR, with
every clip separately editable, every cue audible at its position, and the duck
applied at the level requested.

Not proven here: this run used the assistant's existing narration WAVs and
rendered scenes. It did not re-record narration, re-render scenes, or regenerate
captions; those steps are separate surfaces that this page does not exercise. No
Debian or Windows export was run for this page.

The GUI journey reads the timeline through the accessibility tree and the
screenshots. It does not click into 542 individual clips; the per-clip behaviour
(select, move, trim, undo) is what the CLI section above drives, and both observe
the same project.

## The three hosts at this revision

`cargo test --workspace` and `flutter test --no-pub` on each host, at `2a1eddfa`
plus this pass's docs:

| Lane | macOS M5 | Debian i5-13500T | Windows Core 5 120U |
|---|---|---|---|
| Rust discovered | 1 045 | 1 044 | 1 024 |
| Rust passed | 1 012 | 1 011 | 991 |
| Rust ignored | 33 | 33 | 33 |
| Rust failed | 0 | 0 | 0 |
| Flutter passed | 649 | 644 (+5 skipped) | 640 (+9 skipped) |

The differences are `#[cfg]` and privilege, not lost coverage: Debian lacks the two
macOS socket-path tests, Windows lacks 23 Unix-only tests and adds two
Windows-only ones, and the Flutter skips are the macOS file picker, `say`, and
four that need a privilege Windows withheld. The four new Rust tests on this page are
discovered and passing on all three hosts.

The full 317 s export was measured on macOS only. The mixer defect this page
follows was in arithmetic shared by every platform, and the two-mixer parity test
runs on all three, but the 9510-frame export itself was not re-run on Debian or
Windows for this page.
