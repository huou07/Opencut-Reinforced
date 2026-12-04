# A trace buffer that grew with the length of the render

The ten-domain review's *performance* domain found this, and it is the kind of
defect that only a long render exposes.

`crates/or_render/src/trace.rs` keeps per-stage timings so
`OR_RENDER_TRACE=1` can print where a frame went. Each stage held its samples in a
plain `Vec<f64>` that nothing bounded.

## Measured, not assumed

```rust
for _ in 0..200_000 {
    super::sample("probe_stage", 1.0);
}
// PROBE stage=probe_stage n=200000
```

Every offer was kept. A render records about fifteen stages per frame, so a
ten-minute export at 30 fps asks for roughly **270 000 samples per stage** — and a
long session is unbounded. Two consequences beyond memory: `report` clones and
sorts the whole series (`let mut sorted = stage.values.clone();`), and every
`record`/`sample` takes one process-global `Mutex`.

## The bound, and the wrong bound

`MAX_SAMPLES_PER_STAGE = 65_536`, which keeps a full minute of frames at every
stage on a 30 fps timeline.

The obvious fix — stop recording when full — is **wrong here** and is the reason
this has four lanes rather than one. It would report the *opening minute* of a
ten-minute render and label it the run: the percentiles would be an estimate of the
first 5 000 frames presented as an estimate of all 18 000.

So the buffer **thins**: when full, it keeps every other sample and doubles a
stride, offering one arrival in `stride` thereafter. Every part of the run stays
represented, and `received` still counts every arrival so the report can say it
thinned.

```
OR_RENDER_TRACE stage=rd_device n=65536 ... max_ms=12.4 received=270118 thinned=true
```

`n` is what the statistics were computed from; `received` is how many arrived.
Printing only the smaller number would make a long run look like a short one.

## Four lanes, one proven-red message

| lane | what it holds |
|---|---|
| `a_stage_that_is_never_full_keeps_every_sample` | thinning must not start early |
| `a_stage_that_overruns_its_buffer_stays_bounded` | the ceiling exists and `received` still counts |
| `thinning_keeps_samples_from_the_end_of_the_run` | **the whole run, not its opening** |
| `a_name_owns_one_series` | two stages cannot collide |

The third is the one that matters. Proven red by replacing the thinning with the
obvious bound:

```
the last tenth of the run is missing: the largest kept sample is 65535 of 196608
the buffer must have thinned by now
```

That message is the defect stated as a number: the kept maximum is exactly the
buffer size, so everything after it was dropped.

## What this does and does not change

**Changed:** memory for a long traced render is now O(stages × 65 536) instead of
O(frames), and the report says when its statistics were thinned.

**Not changed:** the mutex per sample is still there. Tracing is off unless
`OR_RENDER_TRACE=1` (`enabled()` short-circuits every entry point), so it costs
nothing on a normal run, and making it lock-free would be new unsafe code in a
module that has none — a larger change than this defect justifies. The report still
clones and sorts, but over a bounded series now, so an 80-minute render is no worse
than a 1-minute one.

**Not measured:** the actual memory of a real long traced render before and after.
The probe proves the growth and the lanes prove the bound; a before/after RSS
figure on the 10-minute project was not taken.
