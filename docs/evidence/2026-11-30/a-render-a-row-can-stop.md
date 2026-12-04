# A render a row can watch and stop

Date: 2026-11-30
Host: Debian 13.

## What the row said, and what was true

Row 183 (linked composition) ended with *"the row's render button has no progress percentage or
cancel — a render is a job, and the surface that carries a job's progress belongs to the export
path."* Both halves were accurate:

- `refresh_composition` called `compositions_refresh`, which calls `materialize_motion_scene*` — a
  **blocking** call that returns when the file is written. A window that started one froze for the
  length of the render.
- The motion sweep **did** have a cancel flag, but only `visit_in_order` could raise it (on a
  visitor failure or a worker that stopped delivering). A caller who wanted to stop could only stop
  by failing.

## The three pieces

1. **`for_each_motion_frame_cancellable`** (`crates/or_render/src/motion.rs`) — the same sweep with
   an `Option<&AtomicBool>` an outside caller can raise. It is checked **between frames**, never
   mid-frame: the frame being drawn is finished into the visitor, which then refuses the next one.
   A cancelled sweep answers `MotionSequenceError::Cancelled`, not a raster error — *"somebody asked
   me to stop"* and *"the canvas could not be drawn"* lead a surface to different sentences, and a
   cancellation reported as a defect sends a person looking for a bug that is not there.
2. **`motion_frame_count`** — public, because a surface reporting progress needs the total before
   the first frame exists, and a caller deriving it again would be a second copy of the rounding
   rule that decides whether a partial final frame is drawn.
3. **A job kind and three verbs** — `JobKind::CompositionRender`, and
   `ExportRequest::{RenderComposition, CompositionStatus, CancelComposition}` in the protocol the
   export path already used, plus `or composition render | render-status | cancel-render`. The row's
   render is submitted to the SAME `JobManager` as an export, as its own kind, so a row's progress
   cannot wait behind an unrelated encode in a fairness bucket that does not know the difference.

The render itself is **not** a second implementation: the job body calls
`compositions_refresh_told`, the same function a hand-run refresh goes through, with a sink that
reports progress and carries the cancellation flag. Progress is reported **after** the frame lands
in the encoder, because a bar that runs ahead of the work is a bar nobody can trust.

## Measured, by hand, on a real project

```
$ or composition render --attach s.json --id link-… --json
{"job_id": "6cbe1025-…", "state": "queued"}

$ or composition render-status --attach s.json --job 6cbe1025-… --json
running 74 / 96
succeeded 96 / 96   wrote 96 frame(s) to /tmp/bh/out.mp4

$ or composition render --attach s.json --id link-… --json   # source edited first
$ or composition cancel-render --attach s.json --job …
cancel -> running  Cancellation requested.
cancelled 6 / 106
cancelled 6 / 106   (still stopped five polls later)
```

The cancel landed at frame 6 of 106 and the job never advanced again.

## The lane, and the two rounds it took to make it mean something

`crates/or_app_bridge/src/preview.rs::a_composition_render_reports_progress_and_can_be_stopped`
drives start → cancel → poll through the production submit path, on a real ledger beside a real
project file.

**Round one passed under a sabotage** that disconnected the cancel from the manager, because it
accepted `Queued | Running | Cancelled` — which is every state the job could be in *before* it
finished. A lane that accepts "not finished yet" proves nothing about a cancel.

**Round two** polled to a terminal state and required `Cancelled`, and it was then **flaky**: at
64×36 the whole render could finish between the submit and the cancel, so the assertion raced the
encoder. Two fixes, both honest:

- the fixture grew to **768×432**, so a frame costs real time and the cancel reliably arrives
  mid-render;
- the assertion became **conditional on where the cancel landed**, which is the true rule: a render
  that had already settled cannot be cancelled and reporting success for it is correct, while a
  render still queued or running MUST end cancelled.

**Proven red 4 times out of 4** with the cancel disconnected:

```
a render still in progress when its cancel was accepted must end cancelled, not Succeeded
```

## What is NOT claimed

- The **window** does not draw the bar yet: the bridge verbs exist
  (`ProjectHostHandle::{render_composition, composition_render_status, cancel_composition_render}`)
  and the reasoning in this slice is about the engine and the protocol. Wiring a panel is the next
  increment, and row 183 stays PARTIAL until it lands.
- A scene (rather than code) source still goes through the blocking `materialize_motion_scene`
  inside the job. It is cancellable in the same way a code source is — the sweep is shared — but
  the *progress* it reports comes from the same sink, so the two are equal there and unequal only
  in that nobody has yet watched a scene render's bar.
- `MotionSequenceError::Cancelled` is not mapped to a distinct job failure code; a cancelled job
  ends `Cancelled` through the manager, which is the answer that matters.

## The window, and the failure it produced on the way

The bridge verbs existed and nothing called them. Wiring the panel turned up the defect this
row has produced once before, in a different place:

**The first version reloaded the list when the render was QUEUED.** The ledger is rewritten by the
render itself, so a reload at queue time reads a file the render has not reached — and the row
keeps saying "stale" about a render that has just happened. That is *"looks like it works and never
settles"*, which is the same sentence the row already carries from the day the panel was drawn from
the ledger rather than from the answer.

The reload moved to the moment the job SETTLES. `onRenderFinished` and `onRenderSettled` are the
same rule: nothing on screen may disagree with the file.

Three smaller things the wiring taught:

- **A fake gateway that never recorded the render could not tell a shell that re-reads the ledger
  from one that assumed the answer.** `_FakeProjectGateway.renderComposition` now mutates its own
  list, exactly as the engine does, because the lane's claim is "the row settles" and a fake that
  never moved would make that claim unfalsifiable.
- **`pumpAndSettle` returns before the first poll.** The row asks again every 250 ms; a lane that
  only waited for "settled" would pass on a panel that never polled at all. The lane pumps the
  interval explicitly.
- **The fake's status had to be able to reach a terminal state.** The first version returned a
  never-completing `Completer`, so `pumpAndSettle` timed out — a lane that HANGS rather than one
  that fails, which hid the once-only claim behind a timeout.

## Proven red

- Disconnecting the stop control: `a running render must say how far it has got` failed with
  `Found 0 widgets with text containing 74 of 96`.
- Returning the message instead of the count: same assertion, same sentence — the percentage is the
  claim, not the presence of a status line.

Rust **2287 passed / 0 failed**; Flutter **1121 passed / 6 skipped**; clippy 0; `check-repo.sh`
1718 tracked files. Row 183 → **EXISTING_GOOD**, tally **103 EXISTING_GOOD / 4 PARTIAL / 1 BLOCKED**.
