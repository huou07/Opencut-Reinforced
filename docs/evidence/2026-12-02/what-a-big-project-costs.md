# What a big project costs

**Date:** 2026-12-02
**Question:** a timeline panel opens a project and then reads pages of clips out of it. What do
those two things cost on a project at the ceiling — 2 000 clips — rather than at the fixture's five?

Nobody had measured it. The first attempt measured it **wrong** and nearly became a defect report.

## The wrong number

    $ target/debug/or timeline clips --project big.orproj --track T --json
    126 ms
    $ target/debug/or project summary --file big.orproj
    126 ms

Two different verbs, the same cost — so the page was not the expense and the LOAD was. That part was
right. The 126 ms was not: `target/debug/or` is a **debug** binary, and the codec is a serde derive
over a deeply nested document, which is exactly the shape a debug build punishes.

    debug   summary  137.1 ms
    release summary   15.1 ms
    release page      17.5 ms

Nine times. Reporting the debug number as a product problem would have sent somebody optimising a
path that was already fine.

## The measured numbers

`crates/or_core/tests/project_open_cost.rs` (`#[ignore]`, release) builds a 2 000-clip project
through the public commands, encodes it, and measures the two things a panel does:

    OR_PROJECT_OPEN clips=2000 bytes=4523790 decode=9.70ms page=0.01ms

| what | cost | note |
|---|---|---|
| decode a 4.5 MB / 2 000-clip document | **9.70 ms** | median of five, release |
| answer the first page of 100 clips | **0.01 ms** | after the decode |
| the same open through the CLI | **15.1 ms** | decode plus process start, file read, session |

So **99.9 % of a panel's open is the decode and 0.1 % is the page.** The paging work — the thing a
2000-clip project makes one worry about — is free, because it slices a `Vec` it already holds.

## What this decided

Nothing was changed. 9.70 ms to open a project at the clip ceiling is not a stutter, and the number
that WOULD have argued for work (126 ms) was an artefact of the binary I happened to run. Writing it
down is the point: the next person to wonder whether paging is the cost now has the answer, and the
next person to time a CLI verb has a warning about which binary they are timing.

## What this does NOT claim

- **The 2 000-clip project is TEXT clips.** A media clip needs a media item with probed metadata and
  those constructors are crate-private, so this lane cannot build one. A document of 2 000 media
  clips is larger per clip (a `source_range`, a rate, an id) and its decode is unmeasured. The
  ordering — decode dominates, paging is free — does not depend on the clip kind, but the exact
  millisecond does.
- Nothing here measures the WINDOW. The panel also builds a widget tree, a ruler and a painter, and
  those are Flutter costs this Rust measurement says nothing about. The Linux UI preflight exists for
  that and it passes; it does not report timings.
- The 2 000 is above `MAX_TIMELINE_CLIPS_PER_TRACK` only in aggregate — the per-track ceiling is
  100 000, so this is not the real maximum either. It is the number I could build in one lane.
