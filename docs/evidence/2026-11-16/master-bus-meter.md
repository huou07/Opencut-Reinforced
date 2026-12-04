# The mix can be over while every track is fine

Last reviewed: 2026-11-16

## The defect

The Levels panel measured each track and nothing else. Two tracks at -6 dBFS each
read -6 dBFS, both with zero clipped samples — and their **sum reaches full scale**.
A third of a decibel of summing detail takes it past, the device and the encoder
clamp it, and the export is distorted.

Nothing in the product said so. The person saw two green meters and a ruined file.

## The measurement, before the claim

`a_master_reading_reports_a_sum_that_clips_when_every_track_is_fine` builds two
tracks at 0.5 amplitude and asserts three things at once:

- each track reads **-6.02 dBFS**;
- each track reports **zero** clipped samples;
- the summed block reaches **full scale**.

All three are asserted together on purpose. Asserting only the master would pass
just as well against a mixer that summed wrongly, and asserting only the tracks
would pass against the defect this test exists to catch.

**Proven red** by measuring half the sum in `observe_master_level`:
`the sum of two -6 dBFS tracks must reach full scale, got -6.0206003` — which is
exactly the per-track reading, i.e. the old behaviour.

## The decision that matters most

**The master is measured before the clamp, not after.**

The playback path clamps every sample to [-1, 1] before handing it to the device,
and the export converts with `float_to_s16`, which clamps too. Measuring after
either one would report **exactly 0 dBFS** for everything that reached or passed
the ceiling — a reading that cannot distinguish a signal that touched full scale
from one that went through it. The level is taken on the raw sum; the clamp then
happens for playback as before.

A non-finite sample is measured as it is and zeroed on the way out: a NaN in the
mix is a bug upstream, and hiding it inside the meter would remove the one place
that could have shown it.

## The UI

`MeterPanel` gained `master`, drawn **above** the tracks behind a divider and
labelled `Master` with the key `meter-track-master`. Separate on purpose: the
tracks answer "is this one too loud" and the master answers "is the mix over", and
a person reading a list of green bars needs the second answer to be somewhere
other than a twelfth bar.

A new project starts with `master_levels: None`, so the row is absent until a
block has actually been mixed — the same rule the track rows follow, because a
master showing silence before any audio arrived could not be told from one reading
a silent mix.

## A third state, and why the panel does not hide it

`hold_peak_db` is held, like the tracks, and `reset_meters` clears it with them.
A holder that decays would need a timer whose cadence competes with the audio
thread; a hold plus an explicit reset is the honest minimum, and it is what the
tracks already do.

## Proving the journey is not vacuous

The first version of the journey assertion was `wait_label "Master"` plus the
existing `dBFS` regex — which matches *any* row's reading, so it would pass on a
track row alone. The master's value now carries its own key (`meter-value-master`)
and the journey asserts that key directly, mid-playback, at `00:00:02:07`. A screen
showing a master row with no reading, or the reading of a track under a master
label, fails.

## Three-host gates at `d3ae75f9`

| host | Rust | failed | ignored | journey |
|---|---|---|---|---|
| macOS | **1 213** | 0 | 33 | PASS, 36 steps |
| Debian | **1 212** | 0 | 33 | — queued with the next journey sweep |
| Windows | **1 192** | 0 | 33 | — queued |

Counts were taken with `cargo test --workspace --list` on each host rather than
carried forward: the table first said 1 214/1 213 because I incremented a previous
figure instead of measuring, and the run disagreed.

## Limits

- The master is peak and RMS over a block, not an integrated loudness measurement.
  A short-lived overshoot is reported; a program that is uniformly 3 dB too hot is
  also reported, but neither is a LUFS figure.
- Only the **program** output is metered. Export writes the same block through the
  same mixer, so the two agree by construction rather than by a second
  measurement — and that is why the export path passes a map it discards rather
  than metering again.
