# 2026-11-13 — export throughput on all three hosts

Last reviewed: 2026-11-13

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
| macOS M5 | mp4 | 338.0–466.2 fps | 91.2–128.9 fps | 87.2–146.5 fps |
| macOS M5 | webm | 209.0–516.2 fps | 74.4–110.3 fps | 9.0–13.8 fps |
| macOS M5 | mkv | 213.5–254.0 fps | 78.5–88.1 fps | 32.9–40.7 fps |
| Debian i5-13500T | mp4 | 231.8 fps | 57.9 fps | 73.1 fps |
| Debian i5-13500T | webm | 230.1 fps | 45.4 fps | 14.1 fps |
| Debian i5-13500T | mkv | 227.7 fps | 44.7 fps | 31.5 fps |
| Windows Core 5 120U | mp4 | 112.9 fps | 38.5 fps | 35.8 fps |
| Windows Core 5 120U | webm | 113.1 fps | 39.1 fps | 9.3 fps |
| Windows Core 5 120U | mkv | 113.2 fps | 39.0 fps | 27.9 fps |

`not_measured` is empty on all three hosts.

## How to read these numbers, and how not to

**These are not ceiling measurements.** They are a 90-frame probe of the same
pipeline, and the whole-project rows in the reference are the ones a performance
claim should rest on. Two specific hazards, both observed while taking these:

- The macOS MP4 row moved between 87.2 and 146.5 fps across three runs taken on
  an otherwise idle machine, because 90 frames is short enough for one decode
  stall to dominate the total. The reference's MP4 ceiling (266–268 fps) came from
  a 9 142-frame project and is stable to 0.3 %; this row is not comparable to it
  and does not contradict it.
- A macOS run taken **during** the UI sweep is invalid: it reported mp4 full
  50.7 fps and webm 8.3 fps because the app was rebuilding and running journeys
  at the same time. Those figures were discarded rather than recorded here. The
  numbers above were taken with nothing else running.

What the rows do support: the profile ordering is the same on all three hosts
(MP4 fastest, then MKV, then WebM, because VP9 software encoding dominates), the
Windows host is roughly a third of Debian's full-export rate on every profile, and
every host measures every row, which is what the tooling fix was for.

## Gates at this revision

| Host | `cargo test --workspace` | `flutter analyze` | `flutter test` |
|---|---|---|---|
| macOS (M5) | 994 passed, 0 failed, 33 ignored | clean | 644 passed |
| Debian (i5-13500T) | 993 passed, 0 failed, 33 ignored | clean | 639 passed, 5 skipped |
| Windows (Core 5 120U) | 972 passed, 0 failed, 33 ignored | clean | 639 passed, 5 skipped |

Counts differ by host because tests are platform-scoped, not because a host ran
fewer: the reconciliation table is in
[the testing reference](../../reference/testing.md). Every host measured its own
row above rather than inheriting another host's.
