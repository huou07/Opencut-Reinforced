# Scopes that count in bands

The histogram, waveform and vectorscope beside the viewer are computed from the
finished frame: one walk over every visible pixel, three statistics. On a 1280×720
preview that walk was a fifth of the frame budget, and the trace said so before
anything was changed.

## The measurement

`OR_RENDER_TRACE=1` on the preview benchmark (`OR_PROJECT_BENCH` pointing at a
real 1280×720, 24 fps project, `--ignored preview_playback_benchmark`), Debian 13,
13th Gen Intel Core i5-13500T, release build:

```
stage=preview_render  median 12.6 ms
stage=preview_publish median  8.1 ms     <- the whole post-render step
stage=preview_scopes  median  7.5 ms     <- after the publish stage was split
```

7.5 ms of a 41.7 ms frame period (24 fps), paid on every presented frame, for a
panel drawn beside the picture. The pacing itself was healthy — 0 dropped frames,
23.8–24.0 fps — which is why this was invisible until the stage was named.

## What shipped

`or_render::scopes::measure` splits the rows into up to eight bands and each band
counts into its own `Scopes`; `Scopes::add_assign` sums them. Three properties make
that safe rather than lucky:

- **A scope is a bag of counts.** No statistic here depends on where a pixel was
  or which order pixels were read in, so partitioning the rows cannot change any
  of the three answers — only which thread incremented which bin.
- **The bands partition the rows.** Band `b` reads `b*h/bands .. (b+1)*h/bands`,
  which covers every row exactly once even when the height does not divide by the
  band count. A band that overlapped its neighbour would count rows twice and a
  gap would drop them, so the boundary formula is pinned for heights 480, 721,
  1080 and 1081.
- **The per-pixel divisions became tables.** The reduced-grid waveform column and
  the vectorscope cell are both functions of a value with at most 256 cases, so a
  1080p frame no longer pays 2 million integer divisions for them. The tables are
  checked against the formulas over their whole domain, because a picture of
  random noise does not visit every luma level and a table that is wrong at one
  level can survive a comparison against a real frame.

The threshold at which the split happens is 262 144 pixels (the same
`MIN_BANDED_PIXELS` the blur passes use): below it the spawn costs more than the
split saves, so a small preview frame is counted on the calling thread.

## The mutants

| mutant | result |
|---|---|
| a band's end boundary is inclusive (`end + 1`) | `a_banded_measurement_is_the_serial_measurement` FAILED (rows counted twice) |
| the reduced-grid waveform column mapping dropped (`column % WAVEFORM_COLUMNS`) | the same lane FAILED |
| the luma band table divides by 255 instead of `LEVELS` | `the_lookup_tables_are_the_formulas_they_replaced` FAILED |
| the vectorscope table divides by 255 instead of 256 | the same lane FAILED |
| clamping the table entries to the last band/cell | **SURVIVED, and that is the finding**: with `LEVELS` 256, `WAVEFORM_BANDS` 128 and `VECTORSCOPE_SIZE` 64 the formula cannot leave the grid, so the clamp was dead code. It was removed rather than kept, and the lane now asserts the last level lands in the last band so a future constant change cannot silently turn the table into an out-of-bounds index |

## What it bought

Same host, same fixture, three seconds per row:

```
preview_scopes   median 7.5–8.4 ms -> 2.7–2.8 ms
preview seek     mean   63.5 ms    -> 44.8 ms
preview scrub    mean   29.4 ms    -> 23.5 ms   (60 seeks)
pacing           23.8–24.0 fps, 0 dropped frames, before and after
```

The seek and scrub wins are larger than the scope win alone because a seek
publishes a frame and then immediately asks for another: the publish step sits on
the critical path twice per seek.

## What this does NOT establish

- It does not make the scopes free. 2.8 ms of a 41.7 ms frame period is still a
  cost, and on a host with fewer cores the bands will buy less.
- It says nothing about a GPU scope. A scope could be computed in a shader while
  the frame is still on the GPU, which would remove the CPU walk entirely; that is
  a second backend, not a band split, and this page does not claim it.
- The band count is not tuned per host. Eight is the cap, the available
  parallelism decides below it, and that choice is a measured default rather than
  an optimum.
