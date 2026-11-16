# 2026-11-13 — export throughput on all three hosts

Last reviewed: 2026-11-14

Scope: the ignored `export_media_benchmark` test driven through
`scripts/bench_export.py`, run on all three mission hosts after the tooling fix
that made the harness work on Windows. Rows are the three delivery profiles the
product ships. Workload definitions and the profile contract live in
[export](../../features/export.md); the ceilings the rows are read against are in
[the performance reference](../../reference/export-performance.md).

## Why this row exists

The previous checkpoint recorded that no three-host benchmark had been re-run at
its revision, so every export number in the reference still described
`0b49616f`. The Windows leg additionally could not measure anything at all:
`scripts/bench_export.py` defaulted `--work` to `TMPDIR` or `/tmp`, which on
Windows produced the drive-relative `\tmp\or-export-bench\bench-4s.mp4` and made
the Rust side refuse the path (`source path: Invalid`), so all nine rows came back
`NOT MEASURED` with `BENCH exit=3`. Fixed in `5c4d90d7` by using
`tempfile.gettempdir()`.

## The rows

Fixture: 4 s 1920x1080 H.264+AAC clip, 90 frames per row. Every row is
`decode` (decode only), `render` (decode + composite to the export surface) or
`full` (decode + composite + encode + mux + write).

| Host | Profile | decode | render | full |
|---|---|---:|---:|---:|
| macOS M5 | mp4 | 441.3–538.2 fps | 120.2–133.4 fps | 148.7–154.6 fps |
| macOS M5 | webm | 533.7–548.4 fps | 129.0–132.9 fps | 23.5–24.0 fps |
| macOS M5 | mkv | 518.8–528.9 fps | 122.0–130.1 fps | 67.6–71.3 fps |
| Debian i5-13500T | mp4 | 225.8 fps | 59.2 fps | 75.8 fps |
| Debian i5-13500T | webm | 229.7 fps | 44.9 fps | 13.9 fps |
| Debian i5-13500T | mkv | 237.1 fps | 45.0 fps | 30.2 fps |
| Windows Core 5 120U | mp4 | 103.4 fps | 39.2 fps | 35.8 fps |
| Windows Core 5 120U | webm | 113.7 fps | 39.3 fps | 9.3 fps |
| Windows Core 5 120U | mkv | 112.9 fps | 39.3 fps | 28.1 fps |

macOS and Debian were re-measured on 2026-11-14 (three consecutive runs on macOS,
one on Debian); Windows was re-measured once on 2026-11-14. The Debian and Windows
rows reproduced their earlier figures within noise — Debian mp4 full 73.1 → 75.8,
Windows mp4 full 35.8 → 35.8, Windows webm full 9.3 → 9.3 — so those two hosts'
rows stand as taken. The macOS rows did not: see the correction below.

`not_measured` is empty on all three hosts.

## How to read these numbers, and how not to

**These are not ceiling measurements.** They are a 90-frame probe of the same
pipeline, and the whole-project rows in the reference are the ones a performance
claim should rest on. Two specific hazards, both observed while taking these:

- A macOS run taken **during** the UI sweep is invalid: it reported mp4 full
  50.7 fps and webm 8.3 fps because the app was rebuilding and running journeys
  at the same time. Those figures were discarded rather than recorded here.
- A 90-frame probe of a *loaded* host is invalid in a subtler way, and that is
  the correction below: the numbers look plausible, they are internally
  consistent, and they are half the truth.

## Correction (2026-11-14): the macOS rows were taken on a loaded host

The macOS rows above were first committed as mp4 full **87.2–146.5**, webm
**9.0–13.8** and mkv **32.9–40.7**, with a note that the spread was "one decode
stall dominating" a 90-frame probe. Re-measuring the same binary on the same host
three times on 2026-11-14 gave:

| Row | First record (3 runs) | Re-measured (3 runs) | Ratio |
|---|---|---|---|
| mp4 full | 87.2 / 146.5 / 100.4 | 148.7 / 153.5 / 154.6 | ~1.5x |
| webm full | 11.5 / 9.0 / 13.8 | 24.0 / 23.9 / 23.5 | **~2.1x** |
| mkv full | 35.9 / 32.9 / 40.7 | 69.5 / 71.3 / 67.6 | **~1.9x** |
| mp4 decode | 466.2 / 432.8 / 338.0 | 477.8 / 538.2 / 441.3 | ~1.2x |

The re-measured runs are tight to about ±2 % per row, which is what a stable
measurement looks like; the first set is not. The cause is host load, not a code
change: the output byte counts are identical (`3 705 513` B for mp4, `6 957 539` B
for webm, `149 679 623` B for mkv on both sets), the FFmpeg prefix and its dylib
dates are unchanged, and no commit between the two sets touches the encoder, the
renderer's frame path or `preview.rs`'s export loop. The earlier set was taken in
the same window as a UI sweep and two benchmarks — the exact mistake this page's
own "how to read" section warns about, made one level up: the run *was* separate
from the sweep, but the host was still settling from it.

So the honest reading is: **the first macOS record is unusable as a comparison
figure and is replaced**, and the difference between the two is evidence about
measurement discipline rather than about the product. Debian and Windows
reproduced their own rows, which is what makes the macOS shift attributable to
that one host's state rather than to the build.

What the rows do support, with the corrected macOS set:

- **The profile ordering is the same on all three hosts** for the MP4 and MKV
  rows: MP4 ahead of MKV. WebM is last on macOS (24.0) and Debian (13.9) but the
  Windows row (9.3 against MKV 28.1) is last by a wider margin — VP9 software
  encoding dominates the full path everywhere, and the gap widens on the thinnest
  part.
- **The hosts are ordered macOS > Debian > Windows on every profile**, by roughly
  2x per step on MP4 full (154.6 / 75.8 / 35.8) and further apart on WebM full
  (24.0 / 13.9 / 9.3). The Windows-to-Debian ratio is *not* uniform: 0.47 on MP4
  full, 0.67 on WebM full, 0.93 on MKV full. The earlier version of this page said
  "roughly a third on every profile", which the re-measured rows do not support;
  FFV1 on Windows is within 7 % of Debian, so the gap that is real is confined to
  the encoder-bound profiles.
- **Every host measures every row**, `not_measured: []` on all three, which is what
  the tooling fix was for.

## Gates at this revision

| Host | `cargo test --workspace` | `flutter analyze` | `flutter test` |
|---|---|---|---|
| macOS (M5) | 1 001 passed, 0 failed, 33 ignored | clean | 647 passed |
| Debian (i5-13500T) | 1 000 passed, 0 failed, 33 ignored | clean | 642 passed, 5 skipped |
| Windows (Core 5 120U) | 980 passed, 0 failed, 33 ignored | clean | 639 passed, 8 skipped |

Counts differ by host because tests are platform-scoped, not because a host ran
fewer: the reconciliation table is in
[the testing reference](../../reference/testing.md). Every host measured its own
row above rather than inheriting another host's.

## Re-run 2026-11-16: taken on a loaded host, recorded as such

The compositing work since 2026-11-14 changed the layer path (blend modes, masks,
chroma key, curves, wheels, lookup tables, scopes), so the table was re-taken at
`73278d7a`. **The host was not idle**, and the numbers are therefore not comparable
with the corrected set above:

```
load averages: 6.64 5.75 4.06     (DeepSeek 40.7%, WindowServer 39.8%)
decode mp4  431.6 fps   render mp4  105.5 fps   full mp4   92.4 fps   3 705 546 B
decode webm 228.8 fps   render webm  76.3 fps   full webm  13.4 fps   6 957 539 B
decode mkv  329.5 fps   render mkv  100.5 fps   full mkv   41.1 fps 149 679 623 B
```

Two facts make this a host effect rather than a product change:

- **webm and mkv output are byte-identical** to the recorded set
  (`6 957 539` and `149 679 623` B), so the same work produced the same bytes; mp4
  differs by 33 bytes out of 3 705 513, which is encoder-run variance rather than a
  different path.
- A second run minutes later, with the same load, moved mp4 full from 66.1 to 92.4
  fps — a 40 % swing on one row with nothing rebuilt. A figure that moves 40 % under
  identical code is a measurement of the host.

**The corrected table above stands.** This re-run is recorded to say what was done
and why it does not update the product's figures; re-taking it needs an idle host and
the same three-run protocol the correction above used.
