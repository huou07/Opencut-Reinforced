# What a preview snapshot costs, measured before touching it

Last reviewed: 2026-11-16
Outcome: **measured, deliberately not changed.**

## The question

The viewer ticks `previewTick` every 16 ms, and every snapshot carries the **whole**
scope payload and the whole per-track meter list — whether or not the Scopes or
Levels tool is open. A histogram, a waveform, a vectorscope and four channel
histograms are 37 888 `u32`s per snapshot. That looked like the obvious thing to
make conditional.

## The measurement

Two lanes in `crates/or_app_bridge/src/api/project_preview.rs`:

- `a_snapshot_carries_one_hundred_and_fifty_kilobytes_of_scopes` pins the payload
  size (37 888 values, **151 552 bytes**), so a future change to the scopes'
  resolution changes a number somebody has to look at rather than quietly making
  the tick heavier.
- `building_a_snapshot_prints_its_cost_with_and_without_scopes` builds the whole
  `ProjectPreviewStateView` 2 000 times with and after 50 warm-up calls each, and
  prints the average. It **prints rather than asserts a threshold**: a wall-clock
  assertion on a shared machine is a flaky test, while a printed figure is evidence.

On the M5, at `160e4058`:

| snapshot | per call |
|---|---|
| without scopes | **0.09 µs** |
| with scopes | **20.16 µs** |

With scopes, per tick:

- **0.126 %** of the 16 ms budget;
- **1.26 ms of CPU per second** at 62.5 ticks.

## The decision

**Not changed.** 151 KB *sounds* expensive, and 224× the empty case *sounds*
expensive, but against the tick it is one thousandth of the budget. Making the
payload conditional would mean the bridge and the app agreeing on when a scope is
wanted — a second piece of state to keep in step with a panel that can be opened
and closed at any moment — in exchange for 1.26 ms of CPU per second. That is the
shape of change the mission forbids: "do NOT add caches, thread pools or native
backends before proving benefit".

The lane stays in the tree so the next person who suspects this cost can read it
instead of re-deriving it, and so a real regression — the payload doubling, or the
build path getting slower than the budget it lives in — shows up as a changed
number in a test run rather than as a stutter somebody has to chase.

## Three-host gates at `ac8618f1`

| host | Rust | failed | ignored |
|---|---|---|---|
| macOS | **1 212** | 0 | 33 |
| Debian | **1 211** | 0 | 33 |
| Windows | **1 191** | 0 | 33 |

`check-repo.sh` PASS; `cargo fmt --check` clean. Two lanes added, no behaviour
changed.

## What would change the answer

- The payload growing by an order of magnitude (the size lane would say so).
- The per-call cost crossing roughly **160 µs**, which is 1 % of the tick.
- The tick cadence rising (a faster preview), which divides the same budget.

None of those is true today, and the numbers are here so the next decision is made
against them rather than against a guess.

## A note on the measurement itself

The first draft of the lane failed to compile because I reached for
`crate::preview::PlaybackSnapshot`; the type is `or_runtime::PlaybackSnapshot` and
has no `speed` field. Recorded because the fixture is the part of a measurement
most likely to be wrong: a benchmark that silently builds the wrong thing reports
a number nobody can act on.
