# 2026-11-13 — four UI journeys on macOS at the closing revision

Last reviewed: 2026-11-13

Scope: the local macOS host (Apple M5, macOS 27.2) at `b56fea47` / `b3e3adb1`.
The full app was driven through the real Rust host by `scripts/or_ui.py`, with each
action naming a widget key, semantics label or visible text — never a screen
coordinate. This is behavioural evidence, not a gate result: a green `cargo test`
or `flutter test` says nothing about whether a person can use the thing.

## Result

| Journey | Result | Steps | What it establishes |
|---|---|---|---|
| `export-text` | **PASS** | 30 | Import → insert → add a title over it → save → export through the dialog → receipt |
| `save-reopen` | **PASS** | 25 | Save, close, reopen from the recent list, canonical state intact |
| `clip-reverse` | **PASS** | 21 | The reverse control is reachable and commits the clip setting |
| `caption-style` | **PASS** | 17 | Caption styling path is reachable and applies |

## The export was checked independently

A passing job is not a valid file, so the artifact was probed and decoded rather
than trusted:

```
codec_name=h264   width=1440   height=1080   nb_read_frames=150
codec_name=aac    nb_frames=236
format_name=mov,mp4   duration=5.013   size=108161
pix_fmt=yuv420p   color_range=tv   color_space=bt709   avg_frame_rate=30/1
```

`-count_frames` decoded all 150 video frames with no error, so the file is not a
truncated stub. Colour metadata is what the spec requires for SDR delivery:
`tv` range and `bt709`.

Two frames were extracted and looked at, because a probe cannot say whether the
right picture is in the file:

- at **0.2 s** the frame is the blue clip with `Benchmark title` centred over it —
  the video layer and the text layer are both present and composited;
- at **2.5 s** the same title is over black, because the 0.5 s source clip has
  ended and the title clip outlasts it.

That second frame is the interesting one: it is what the timeline actually says,
not a bug. It also means the PNG is a fine test of layer independence — a wrong
compositor would either keep the last video frame frozen or lose the title.

## What these runs do not claim

The harness states its own limits in every report, and they hold here: it drives a
debug app through the Flutter test binding, so the screenshots are not a claim
about an installed or packaged release build, and timing measured this way is
debug-mode evidence. The OS file picker is the one substituted host integration, so
these are not native file-dialog claims. Nothing here was run on Debian or Windows
this pass; on Windows a GUI would additionally need `schtasks /IT`, since an SSH
session has no window station.

## Reproducing

```sh
python3 scripts/or_ui.py --target macos --report-dir /tmp/or-final-export run scripts/ui_scenarios/export-text.json
python3 scripts/or_ui.py --target macos --report-dir /tmp/or-final-save   run scripts/ui_scenarios/save-reopen.json
python3 scripts/or_ui.py --target macos --report-dir /tmp/or-final-reverse run scripts/ui_scenarios/clip-reverse.json
python3 scripts/or_ui.py --target macos --report-dir /tmp/or-final-caption run scripts/ui_scenarios/caption-style.json
```

Artifacts (`report.json`, per-step transcript, screenshots, the `.orproj` the
scenario built and the exported file) are under each `--report-dir`.
