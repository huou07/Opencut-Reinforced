# A water mark that looked like a leak

**Date:** 2026-12-02
**Question:** a long-lived session that exports several PNG sequences climbs from 5 MB to 550 MB of
RSS. Is that the product holding onto memory, or something else?

**Answer: a water mark, not a leak — and the holder is the software rasteriser, not OR.**

This page exists because the first number I took would have been a wrong bug report.

## What I measured first

One session, one 6-second 1080p clip, exports of 180 frames each:

| after | RSS |
|---|---|
| session start | 5 428 kB |
| one 1080p export | 202 568 kB |
| one 320×180 export | 393 320 kB |
| one 640×360 export | 516 884 kB |
| one 1920×1080 export | 545 736 kB |
| + 4 more at 1080p / 320×180 | 553 564 kB (flat) |
| + 3 repeats at one size | 549 804 kB (flat) |

Knowing that the growth **stopped** is what separates a high-water mark from a leak. A leak keeps
climbing with work; this stopped as soon as the set of distinct pipelines stopped growing.

## What actually holds it

    /usr/lib/x86_64-linux-gnu/libvulkan_lvp.so      Lavapipe, software Vulkan
    /usr/lib/x86_64-linux-gnu/libLLVM.so.19.1       36 MB resident, LLVM itself

This host has no discrete GPU. Lavapipe compiles every pipeline with LLVM the first time it is used,
and the compiled code plus its arenas stay for the life of the process. The anonymous resident set is
149 `rw-p` mappings totalling 436 MB, the largest a single 65 MB block — that is a JIT arena, not one
of our buffers.

**A fresh process doing ONE 1080p export and then nothing: 5 492 kB → 5 492 kB.** No growth at all
when the export happens in a process that then exits, which is what a short CLI export does.

## What it is not

OR's own pools are bounded, and I checked each rather than assuming:

- `CompositorPool` — 2 targets, 8 sources (`MAX_TARGETS`, `MAX_SOURCES`).
- `RgbaReadbackPool` — `if entries.len() < CompositorPool::MAX_TARGETS`.
- `UserShaderPipelineCache` — `MAX_ENTRIES`, evicting the oldest.
- `RenderResources.video_sessions` — `VIDEO_SESSION_CACHE_CAPACITY = 4`.
- `JobManager` — `max_records` with `evict_oldest_terminal`.

The NV12 scratch pool is the ONE that does not bound its entries on the same-size path: `give_back`
clears the pool when the SIZE changes and pushes unconditionally otherwise, where its RGBA sibling
caps at `MAX_TARGETS`. I could not construct a case that grows it, because the exporter holds one
pending plane at a time — but the asymmetry is real and is recorded below rather than fixed blind.

## The residual nobody should call zero

With the RELEASE binary and the same three sizes run TWICE, the second pass still added ~10 MB
(541 → 551 MB) and then levelled. Growth that is sub-linear and stops is consistent with LLVM's own
arena high-water marks per distinct pipeline, not with a per-export retention. **I did not prove
that.** Proving it would need `heaptrack` or `valgrind --tool=massif` on this host, which is not
installed, and a decision about whether a software-rasteriser water mark is a product problem at all
(it is not: a real GPU driver does not JIT with LLVM on the host CPU).

## What this decided

**Nothing was changed.** The number that alarmed me was the debug-like cost of software Vulkan on a
host with no GPU, and the honest response is to write down what was measured and what was not.

## What this does NOT claim

- That OR cannot leak GPU memory. This examined the resident set after export sequences and found a
  bounded, plateauing curve with no per-export slope; a leak that only appears on a real GPU driver,
  or only in the preview loop, would not show here.
- That 550 MB is acceptable on this host. It is not a product figure — it is the price of rendering
  1080p through Lavapipe, and the quality page's budgets were measured with the same caveat.
- That the NV12 pool asymmetry is harmless. It is UNREACHED today, not proven safe; a future caller
  that holds several pending planes of one size would grow it without limit.
